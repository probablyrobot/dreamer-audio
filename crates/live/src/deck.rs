//! A netlist read as the parts the live engine knows. The text is the
//! one `daudio-core` makes for ngspice: an element a line, numbers
//! written out, models and subcircuits at its head.

use std::collections::{BTreeMap, BTreeSet};

use crate::written::{Term, Written};

/// One element of a netlist, between nodes named as the netlist names
/// them. Ground is `0`. An element of a subcircuit is named after the
/// one that uses it, `x_u1a.rid`, and so are the nodes inside it.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    Resistor {
        name: String,
        a: String,
        b: String,
        ohms: f64,
    },
    Capacitor {
        name: String,
        a: String,
        b: String,
        farads: f64,
    },
    Inductor {
        name: String,
        a: String,
        b: String,
        henries: f64,
    },
    /// A source of a fixed voltage, or the one that is the input.
    Source {
        name: String,
        a: String,
        b: String,
        volts: f64,
        driven: bool,
    },
    /// A voltage that follows others: across it is each of some nodes'
    /// voltages times a number, and a fixed part.
    Follower {
        name: String,
        a: String,
        b: String,
        terms: Vec<(String, f64)>,
        volts: f64,
    },
    /// A current from `a` through it to `b`, set by the voltage from
    /// `plus` to `minus`.
    Transconductance {
        name: String,
        a: String,
        b: String,
        plus: String,
        minus: String,
        siemens: f64,
    },
    /// An ideal op-amp: no current into its inputs, and whatever its
    /// output must give to hold them at one voltage. It is what an
    /// op-amp is taken as when its own model has parts the engine does
    /// not play.
    OpAmp {
        name: String,
        plus: String,
        minus: String,
        out: String,
    },
    /// A diode, from anode to cathode, of a model of the deck.
    Diode {
        name: String,
        a: String,
        b: String,
        model: String,
    },
    /// A bipolar transistor: collector, base, emitter.
    Bipolar {
        name: String,
        c: String,
        b: String,
        e: String,
        model: String,
    },
    /// A junction field-effect transistor: drain, gate, source.
    Jfet {
        name: String,
        d: String,
        g: String,
        s: String,
        model: String,
    },
    /// A fixed current, from `a` through it to `b`.
    Current {
        name: String,
        a: String,
        b: String,
        amps: f64,
    },
    /// A current from `a` through it to `b` that an expression of
    /// voltages sets: each voltage read is from one node to another.
    Behaved {
        name: String,
        a: String,
        b: String,
        reads: Vec<(String, String)>,
        written: Written,
    },
    /// A cut that is a step late: `b` is held at the voltage `a` had a
    /// step ago, and the current that takes leaves `a` a step later.
    Late { name: String, a: String, b: String },
}

/// A cut: some of what is joined to a node is joined to a copy of it,
/// which has the voltage the node had a step of the model ago, and what
/// that takes is taken from the node a step later. Nothing is lost at
/// rest, and the two sides no longer move each other within a step, so
/// their devices may be solved apart. A circuit that is cut is not the
/// circuit: what a cut costs is for whoever makes it to measure, and
/// one where the far side takes more than the node's own side gives way
/// to does not settle at all.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cut {
    /// The node, as the netlist names it.
    pub node: String,
    /// The elements that go to the copy, by their names in the
    /// netlist; one that is a subcircuit goes with all its parts.
    pub moved: Vec<String>,
}

impl Element {
    /// Each place it names a node.
    fn nodes_mut(&mut self) -> Vec<&mut String> {
        match self {
            Self::Resistor { a, b, .. }
            | Self::Capacitor { a, b, .. }
            | Self::Inductor { a, b, .. }
            | Self::Source { a, b, .. }
            | Self::Diode { a, b, .. }
            | Self::Late { a, b, .. }
            | Self::Current { a, b, .. } => vec![a, b],
            Self::Follower { a, b, terms, .. } => [a, b]
                .into_iter()
                .chain(terms.iter_mut().map(|(node, _)| node))
                .collect(),
            Self::Transconductance {
                a, b, plus, minus, ..
            } => vec![a, b, plus, minus],
            Self::OpAmp {
                plus, minus, out, ..
            } => vec![plus, minus, out],
            Self::Bipolar { c, b, e, .. } => vec![c, b, e],
            Self::Jfet { d, g, s, .. } => vec![d, g, s],
            Self::Behaved { a, b, reads, .. } => [a, b]
                .into_iter()
                .chain(reads.iter_mut().flat_map(|(one, other)| [one, other]))
                .collect(),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Resistor { name, .. }
            | Self::Capacitor { name, .. }
            | Self::Inductor { name, .. }
            | Self::Source { name, .. }
            | Self::Follower { name, .. }
            | Self::Transconductance { name, .. }
            | Self::OpAmp { name, .. }
            | Self::Diode { name, .. }
            | Self::Bipolar { name, .. }
            | Self::Jfet { name, .. }
            | Self::Current { name, .. }
            | Self::Late { name, .. }
            | Self::Behaved { name, .. } => name,
        }
    }

    /// The nodes it is joined to or reads.
    pub fn nodes(&self) -> Vec<&str> {
        match self {
            Self::Resistor { a, b, .. }
            | Self::Capacitor { a, b, .. }
            | Self::Inductor { a, b, .. }
            | Self::Source { a, b, .. }
            | Self::Diode { a, b, .. }
            | Self::Late { a, b, .. }
            | Self::Current { a, b, .. } => vec![a, b],
            Self::Follower { a, b, terms, .. } => [a, b]
                .into_iter()
                .chain(terms.iter().map(|(node, _)| node))
                .map(String::as_str)
                .collect(),
            Self::Transconductance {
                a, b, plus, minus, ..
            } => vec![a, b, plus, minus],
            Self::OpAmp {
                plus, minus, out, ..
            } => vec![plus, minus, out],
            Self::Bipolar { c, b, e, .. } => vec![c, b, e],
            Self::Jfet { d, g, s, .. } => vec![d, g, s],
            Self::Behaved { a, b, reads, .. } => [a, b]
                .into_iter()
                .chain(reads.iter().flat_map(|(from, to)| [from, to]))
                .map(String::as_str)
                .collect(),
        }
    }
}

/// A `.model` card: what kind of device it describes, and its
/// parameters by their names in lower case.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Card {
    /// `d`, `npn`, `pnp`, `njf`, `pjf`, or another, in lower case.
    pub kind: String,
    pub parameters: BTreeMap<String, f64>,
}

impl Card {
    /// A parameter, or what SPICE takes it to be when it is not given.
    pub fn get(&self, name: &str, usual: f64) -> f64 {
        self.parameters.get(name).copied().unwrap_or(usual)
    }
}

/// What the text alone does not say.
#[derive(Debug, Clone, Default)]
pub struct Hints<'a> {
    /// The source that is the input, by its name in the netlist.
    pub input: &'a str,
    /// The subcircuits that are op-amps, by their elements' names: their
    /// nodes are the non-inverting input, the inverting input, the two
    /// supplies and the output. One whose own model the engine cannot
    /// play is taken as ideal, and said to be.
    pub opamps: BTreeSet<&'a str>,
}

/// A netlist as elements.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Deck {
    pub elements: Vec<Element>,
    /// The deck's `.model` cards, by name in lower case.
    pub models: BTreeMap<String, Card>,
    /// What the engine cannot play: the element's name as the netlist
    /// has it, and why. A deck with any is not compiled.
    pub refused: Vec<(String, String)>,
    /// The op-amps taken as ideal, each with what of its own model the
    /// engine does not play.
    pub ideal: Vec<(String, String)>,
    /// The numbers each subcircuit's `.param` lines give, by the
    /// subcircuit's name and theirs in lower case: what its
    /// expressions are written with.
    pub given: BTreeMap<String, BTreeMap<String, f64>>,
    /// Windings that share a core: the coupling's name, the two
    /// inductors' and how much of one's flux goes through the other,
    /// from nothing to one.
    pub couplings: Vec<(String, String, String, f64)>,
    /// The sources an expression sets, until the whole of where they
    /// are is read: one may read a node that another sets.
    pending: Vec<Pending>,
}

/// A `B` source whose expression is not a sum of voltages.
#[derive(Debug, Clone, PartialEq)]
struct Pending {
    name: String,
    a: String,
    b: String,
    /// Whether it sets the voltage across it, and not the current
    /// through it.
    volts: bool,
    term: Term,
}

/// A number as SPICE writes it: `1e4`, `4.7k`, `5Meg`, `100n`.
pub fn number(text: &str) -> Option<f64> {
    if let Ok(value) = text.parse::<f64>() {
        return value.is_finite().then_some(value);
    }
    let lower = text.to_ascii_lowercase();
    let digits = lower
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | 'e')))
        .unwrap_or(lower.len());
    // An `e` that ends the digits is no exponent.
    let (mut head, mut tail) = lower.split_at(digits);
    if head.ends_with('e') {
        head = &head[..head.len() - 1];
        tail = &lower[head.len()..];
    }
    let value: f64 = head.parse().ok()?;
    let scale = if tail.starts_with("meg") {
        1e6
    } else {
        match tail.chars().next()? {
            't' => 1e12,
            'g' => 1e9,
            'k' => 1e3,
            'm' => 1e-3,
            'u' => 1e-6,
            'n' => 1e-9,
            'p' => 1e-12,
            'f' => 1e-15,
            _ => return None,
        }
    };
    Some(value * scale)
}

/// A subcircuit as it was written.
#[derive(Debug, Clone, Default)]
struct Subcircuit {
    pins: Vec<String>,
    lines: Vec<String>,
    /// Its `.param` lines' numbers, by name in lower case.
    values: BTreeMap<String, f64>,
}

/// Reads a `.param` line's numbers: `.param mu=100 ex=1.4`. One that is
/// not a number is left out, and what uses it is then refused by its
/// name.
fn values_of(line: &str, into: &mut BTreeMap<String, f64>) {
    let rest = line[".param".len()..]
        .to_ascii_lowercase()
        .replace(" =", "=")
        .replace("= ", "=");
    for word in rest.split_whitespace() {
        if let Some((key, value)) = word.split_once('=')
            && let Some(value) = number(value.trim_matches(|c| c == '{' || c == '}'))
        {
            into.insert(key.to_owned(), value);
        }
    }
}

/// Where a line is read: at the top, or inside a use of a subcircuit,
/// whose own nodes and elements are named after it.
struct Inside<'a> {
    name: &'a str,
    nodes: &'a BTreeMap<String, String>,
}

/// How deep a subcircuit may use another.
const DEPTH: usize = 8;

impl Deck {
    /// Makes a cut. The copy is a node named after the node and the
    /// cut's number. Refused where the node is ground or nothing that
    /// is to be moved is joined to it.
    pub fn cut(&mut self, cut: &Cut, number: usize) -> Result<(), String> {
        let node = cut.node.to_ascii_lowercase();
        if node == "0" {
            return Err("ground is not cut".to_owned());
        }
        let copy = format!("{node}#cut{number}");
        let mut moved = 0;
        for element in &mut self.elements {
            let name = element.name().to_owned();
            let goes = cut.moved.iter().any(|one| {
                let one = one.to_ascii_lowercase();
                name == one || name.starts_with(&format!("{one}."))
            });
            if !goes {
                continue;
            }
            for place in element.nodes_mut() {
                if *place == node {
                    place.clone_from(&copy);
                    moved += 1;
                }
            }
        }
        if moved == 0 {
            return Err(format!(
                "nothing of {} is joined to {node}",
                cut.moved.join(", ")
            ));
        }
        self.elements.push(Element::Late {
            name: format!("cut{number}"),
            a: node,
            b: copy,
        });
        Ok(())
    }

    /// Reads a `.model` card, its continuation lines joined to it:
    /// `.model NAME KIND(KEY=VALUE ...)`.
    fn card(&mut self, line: &str) {
        let rest = line[".model".len()..].trim();
        let Some((name, rest)) = rest.split_once(char::is_whitespace) else {
            return;
        };
        let rest = rest.trim();
        let (kind, parameters) = match rest.split_once('(') {
            Some((kind, parameters)) => (kind, parameters),
            None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
        };
        let mut card = Card {
            kind: kind.trim().to_ascii_lowercase(),
            parameters: BTreeMap::new(),
        };
        for word in parameters
            .split(|c: char| c.is_whitespace() || c == ',' || c == '(' || c == ')')
            .filter(|word| !word.is_empty())
        {
            if let Some((key, value)) = word.split_once('=')
                && let Some(value) = number(value)
            {
                card.parameters.insert(key.to_ascii_lowercase(), value);
            }
        }
        self.models.insert(name.to_ascii_lowercase(), card);
    }

    /// Reads a netlist. A subcircuit is read as the elements it is made
    /// of, where they are all ones the engine plays.
    pub fn read(text: &str, hints: &Hints<'_>) -> Self {
        let mut deck = Self::default();
        // A line with those that continue it.
        let mut joined: Vec<String> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            match (line.strip_prefix('+'), joined.last_mut()) {
                (Some(more), Some(last)) => {
                    last.push(' ');
                    last.push_str(more.trim());
                }
                _ => joined.push(line.to_owned()),
            }
        }
        let mut subcircuits: BTreeMap<String, Subcircuit> = BTreeMap::new();
        let mut top: Vec<&str> = Vec::new();
        let mut open: Option<(String, Subcircuit)> = None;
        let mut values = BTreeMap::new();
        for line in &joined {
            let lower = line.to_ascii_lowercase();
            if lower.starts_with(".model") {
                deck.card(line);
            } else if lower.starts_with(".param") {
                match &mut open {
                    Some((_, subcircuit)) => values_of(line, &mut subcircuit.values),
                    None => values_of(line, &mut values),
                }
            } else if lower.starts_with(".subckt") {
                let mut words = lower.split_whitespace().skip(1);
                let name = words.next().unwrap_or_default().to_owned();
                open = Some((
                    name,
                    Subcircuit {
                        pins: words.map(str::to_owned).collect(),
                        lines: Vec::new(),
                        values: BTreeMap::new(),
                    },
                ));
            } else if lower.starts_with(".ends") {
                if let Some((name, subcircuit)) = open.take() {
                    subcircuits.insert(name, subcircuit);
                }
            } else if line.is_empty() || line.starts_with('*') || line.starts_with('.') {
            } else if let Some((_, subcircuit)) = &mut open {
                subcircuit.lines.push(line.clone());
            } else {
                top.push(line);
            }
        }
        for line in top {
            deck.line(line, hints, &subcircuits, None, &values, 0);
        }
        deck.given = subcircuits
            .iter()
            .map(|(name, subcircuit)| (name.clone(), subcircuit.values.clone()))
            .collect();
        deck.settle(&BTreeSet::new());
        if !hints.input.is_empty()
            && !deck
                .elements
                .iter()
                .any(|element| matches!(element, Element::Source { driven: true, .. }))
        {
            deck.refused.push((
                hints.input.to_ascii_lowercase(),
                "the source that is the input is not in the netlist".to_owned(),
            ));
        }
        deck
    }

    /// Makes of the sources an expression sets what the engine plays,
    /// once all of where they are is read. `outside` are the nodes that
    /// more than what was read here may be joined to.
    ///
    /// A current an expression sets is played as it is written. A
    /// voltage an expression sets is not something the engine solves
    /// for: but where it is from a node to ground, and nothing reads
    /// that node but other expressions, it is written out in each of
    /// them, which is the same circuit. That is how a tube's model is
    /// written: one source works a voltage out, another makes a current
    /// of it.
    fn settle(&mut self, outside: &BTreeSet<String>) {
        let pending = core::mem::take(&mut self.pending);
        let (voltages, mut currents): (Vec<Pending>, Vec<Pending>) =
            pending.into_iter().partition(|one| one.volts);
        // The nodes an expression sets, each with it.
        let mut set: Vec<(String, Term)> = Vec::new();
        let mut dropped: BTreeSet<String> = BTreeSet::new();
        for one in voltages {
            let (node, term) = if one.b == "0" {
                (one.a.clone(), one.term.clone())
            } else if one.a == "0" {
                (
                    one.b.clone(),
                    Term::One(crate::written::One::Minus, Box::new(one.term.clone())),
                )
            } else {
                self.refused.push((
                    one.name,
                    "a voltage set by an expression between two nodes neither of which is \
                     ground: the live engine plays one only from a node to ground"
                        .to_owned(),
                ));
                continue;
            };
            // What else is on the node: a part from it to ground takes
            // its current from the source and changes nothing, and
            // anything else would have to be solved for.
            let mut hangs: Option<String> = outside
                .contains(&node)
                .then(|| "a pin of its model".to_owned());
            let mut to_ground = Vec::new();
            for element in &self.elements {
                if !element.nodes().contains(&node.as_str()) {
                    continue;
                }
                match element {
                    Element::Resistor { name, a, b, .. }
                    | Element::Capacitor { name, a, b, .. }
                    | Element::Inductor { name, a, b, .. }
                        if a == "0" || b == "0" =>
                    {
                        to_ground.push(name.clone());
                    }
                    other => hangs = hangs.or_else(|| Some(other.name().to_owned())),
                }
            }
            for other in &currents {
                if other.a == node || other.b == node {
                    hangs = hangs.or_else(|| Some(other.name.clone()));
                }
            }
            match hangs {
                Some(what) => self.refused.push((
                    one.name,
                    format!(
                        "a voltage set by an expression with {what} on it: the live engine \
                         plays one only where nothing but other expressions reads it"
                    ),
                )),
                None => {
                    dropped.extend(to_ground);
                    set.push((node, term));
                }
            }
        }
        self.elements
            .retain(|element| !dropped.contains(element.name()));
        // Each written out where it is read, one inside another as far
        // as they go.
        for one in &mut currents {
            let mut rounds = 0;
            while let Some((node, term)) = set.iter().find(|(node, _)| one.term.reads(node)) {
                if rounds == DEPTH * set.len() {
                    self.refused.push((
                        one.name.clone(),
                        "a source set by expressions that read one another in a ring".to_owned(),
                    ));
                    break;
                }
                one.term = one.term.clone().with(node, term);
                rounds += 1;
            }
        }
        for one in currents {
            if set.iter().any(|(node, _)| one.term.reads(node)) {
                continue;
            }
            if let Some((terms, amps)) = one.term.sum()
                && terms.is_empty()
            {
                self.elements.push(Element::Current {
                    name: one.name,
                    a: one.a,
                    b: one.b,
                    amps,
                });
                continue;
            }
            match one.term.written() {
                Ok((written, reads)) => self.elements.push(Element::Behaved {
                    name: one.name,
                    a: one.a,
                    b: one.b,
                    reads,
                    written,
                }),
                Err(why) => self.refused.push((
                    one.name,
                    format!("a source set by an expression the live engine does not play: {why}"),
                )),
            }
        }
    }

    /// Reads one element.
    #[allow(clippy::too_many_lines)]
    fn line(
        &mut self,
        line: &str,
        hints: &Hints<'_>,
        subcircuits: &BTreeMap<String, Subcircuit>,
        inside: Option<&Inside<'_>>,
        values: &BTreeMap<String, f64>,
        depth: usize,
    ) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let own = words[0].to_ascii_lowercase();
        let name = match inside {
            Some(inside) => format!("{}.{own}", inside.name),
            None => own.clone(),
        };
        let named = |node: &str| -> String {
            let node = node.to_ascii_lowercase();
            match inside {
                _ if node == "0" => node,
                Some(inside) => inside
                    .nodes
                    .get(&node)
                    .cloned()
                    .unwrap_or_else(|| format!("{}.{node}", inside.name)),
                None => node,
            }
        };
        let node = |at: usize| words.get(at).map(|word| named(word));
        let value = |at: usize| words.get(at).and_then(|word| number(word));
        let two = |deck: &mut Self, what: &str| -> Option<(String, String, f64)> {
            match (node(1), node(2), value(3)) {
                (Some(a), Some(b), Some(value)) if value > 0.0 => Some((a, b, value)),
                _ => {
                    deck.refused
                        .push((name.clone(), format!("its {what} cannot be read: `{line}`")));
                    None
                }
            }
        };
        match own.chars().next() {
            Some('r') => {
                if let Some((a, b, ohms)) = two(self, "resistance") {
                    self.elements.push(Element::Resistor { name, a, b, ohms });
                }
            }
            Some('c') => {
                if let Some((a, b, farads)) = two(self, "capacitance") {
                    self.elements
                        .push(Element::Capacitor { name, a, b, farads });
                }
            }
            Some('l') => {
                if let Some((a, b, henries)) = two(self, "inductance") {
                    self.elements.push(Element::Inductor {
                        name,
                        a,
                        b,
                        henries,
                    });
                }
            }
            Some('v') => {
                // `V_9V vcc 0 DC 9e0`, `V_in in 0 DC 0 AC 1`, `Vhi vp chi 1.9`.
                let volts = words
                    .iter()
                    .position(|word| word.eq_ignore_ascii_case("dc"))
                    .map_or_else(|| value(3), |at| value(at + 1));
                match (node(1), node(2), volts) {
                    (Some(a), Some(b), Some(volts)) => {
                        let driven = inside.is_none() && own == hints.input.to_ascii_lowercase();
                        self.elements.push(Element::Source {
                            name,
                            a,
                            b,
                            volts: if driven { 0.0 } else { volts },
                            driven,
                        });
                    }
                    _ => self.refused.push((
                        name,
                        format!("it is not a source of a fixed voltage: `{line}`"),
                    )),
                }
            }
            Some(letter @ ('e' | 'g')) => {
                // `E1 xo 0 x 0 1`, `G1 mid x inp inn 1m`.
                match (node(1), node(2), node(3), node(4), value(5)) {
                    (Some(a), Some(b), Some(plus), Some(minus), Some(by)) if words.len() == 6 => {
                        self.elements.push(if letter == 'e' {
                            Element::Follower {
                                name,
                                a,
                                b,
                                terms: vec![(plus, by), (minus, -by)],
                                volts: 0.0,
                            }
                        } else {
                            Element::Transconductance {
                                name,
                                a,
                                b,
                                plus,
                                minus,
                                siemens: by,
                            }
                        });
                    }
                    _ => self.refused.push((
                        name,
                        format!(
                            "a controlled source that is not one voltage times a number: `{line}`"
                        ),
                    )),
                }
            }
            Some('b') => {
                // `Bmid mid 0 V=(V(vp)+V(vn))/2`, `Bg1 mid x I=689u*tanh(1.45*V(inp,inn))`.
                let written: String = words[3.min(words.len())..].concat().to_ascii_lowercase();
                let (volts, text) = match (written.strip_prefix("v="), written.strip_prefix("i=")) {
                    (Some(text), _) => (true, text),
                    (_, Some(text)) => (false, text),
                    _ => {
                        self.refused.push((
                            name,
                            format!("a source that sets neither a voltage nor a current: `{line}`"),
                        ));
                        return;
                    }
                };
                let (Some(a), Some(b)) = (node(1), node(2)) else {
                    self.refused
                        .push((name, format!("a source with no nodes: `{line}`")));
                    return;
                };
                match Term::read(text, &named, values) {
                    Err(why) => self.refused.push((
                        name,
                        format!(
                            "a source set by an expression the live engine does not play: {why}"
                        ),
                    )),
                    Ok(term) => match (volts, term.sum()) {
                        (true, Some((terms, fixed))) => self.elements.push(Element::Follower {
                            name,
                            a,
                            b,
                            terms: terms.into_iter().collect(),
                            volts: fixed,
                        }),
                        _ => self.pending.push(Pending {
                            name,
                            a,
                            b,
                            volts,
                            term,
                        }),
                    },
                }
            }
            Some('i') => {
                // `Ib inp 0 DC 80n`, `Ib inp 0 80n`.
                let amps = words
                    .iter()
                    .position(|word| word.eq_ignore_ascii_case("dc"))
                    .map_or_else(|| value(3), |at| value(at + 1));
                match (node(1), node(2), amps) {
                    (Some(a), Some(b), Some(amps)) if words.len() <= 5 => {
                        self.elements.push(Element::Current { name, a, b, amps });
                    }
                    _ => self.refused.push((
                        name,
                        format!("it is not a source of a fixed current: `{line}`"),
                    )),
                }
            }
            Some(letter @ ('d' | 'q' | 'j')) => {
                // `D1 a k MODEL`, `Q1 c b e MODEL`, `J1 d g s MODEL`.
                let pins = if letter == 'd' { 2 } else { 3 };
                if words.len() == pins + 2 {
                    let mut nodes = (1..=pins).filter_map(node);
                    let mut next = || nodes.next().unwrap_or_default();
                    let model = words[pins + 1].to_ascii_lowercase();
                    self.elements.push(match letter {
                        'd' => Element::Diode {
                            name,
                            a: next(),
                            b: next(),
                            model,
                        },
                        'q' => Element::Bipolar {
                            name,
                            c: next(),
                            b: next(),
                            e: next(),
                            model,
                        },
                        _ => Element::Jfet {
                            name,
                            d: next(),
                            g: next(),
                            s: next(),
                            model,
                        },
                    });
                } else {
                    self.refused.push((
                        name,
                        format!("its nodes and its model are not all it has: `{line}`"),
                    ));
                }
            }
            Some('x') => {
                let hinted = inside.is_none()
                    && hints
                        .opamps
                        .iter()
                        .any(|one| one.eq_ignore_ascii_case(&own));
                let ideal = |deck: &mut Self, why: String| -> bool {
                    match (node(1), node(2), node(5)) {
                        (Some(plus), Some(minus), Some(out)) if hinted && words.len() == 7 => {
                            deck.elements.push(Element::OpAmp {
                                name: name.clone(),
                                plus,
                                minus,
                                out,
                            });
                            deck.ideal.push((name.clone(), why));
                            true
                        }
                        _ => false,
                    }
                };
                let of = words.last().map(|word| word.to_ascii_lowercase());
                let found = of.as_ref().and_then(|of| subcircuits.get(of));
                let of = of.unwrap_or_default();
                let Some(subcircuit) = found else {
                    let why = format!("the subcircuit {of} is not in the netlist");
                    if !ideal(self, why.clone()) {
                        self.refused.push((name, why));
                    }
                    return;
                };
                if subcircuit.pins.len() + 2 != words.len() || depth >= DEPTH {
                    self.refused.push((
                        name,
                        format!("a use of the subcircuit {of} that does not fit it: `{line}`"),
                    ));
                    return;
                }
                let nodes: BTreeMap<String, String> = subcircuit
                    .pins
                    .iter()
                    .zip(1..)
                    .filter_map(|(pin, at)| Some((pin.clone(), node(at)?)))
                    .collect();
                let mut within = Self::default();
                let scope = Inside {
                    name: &name,
                    nodes: &nodes,
                };
                for line in &subcircuit.lines {
                    within.line(
                        line,
                        hints,
                        subcircuits,
                        Some(&scope),
                        &subcircuit.values,
                        depth + 1,
                    );
                }
                // What its pins are joined to is seen from outside too.
                within.settle(&nodes.values().cloned().collect());
                match within.refused.first() {
                    None => {
                        self.elements.append(&mut within.elements);
                        self.ideal.append(&mut within.ideal);
                        self.couplings.append(&mut within.couplings);
                    }
                    Some((element, why)) => {
                        let why = format!("{element} of its model {of} is {why}");
                        if !ideal(self, why.clone()) {
                            self.refused.push((name, format!("a subcircuit: {why}")));
                        }
                    }
                }
            }
            // `K_T1_1 L_T1_p1 L_T1_p2 0.9997`: two inductors on one core.
            Some('k') => {
                let wound = |at: usize| {
                    words.get(at).map(|word| {
                        let word = word.to_ascii_lowercase();
                        match inside {
                            Some(inside) => format!("{}.{word}", inside.name),
                            None => word,
                        }
                    })
                };
                match (wound(1), wound(2), value(3)) {
                    (Some(one), Some(other), Some(share))
                        if share > 0.0 && share <= 1.0 && one != other =>
                    {
                        self.couplings.push((name, one, other, share));
                    }
                    _ => self
                        .refused
                        .push((name, format!("a coupling that cannot be read: `{line}`"))),
                }
            }
            Some(letter) => {
                let what = match letter {
                    'm' => "a MOSFET",
                    'f' | 'h' => "a source controlled by a current",
                    _ => "an element of a kind it does not know",
                };
                self.refused.push((
                    name,
                    format!("{what}: the live engine does not play one yet"),
                ));
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_as_spice_writes_them() {
        for (text, value) in [
            ("1e4", 1e4),
            ("2.50001e5", 2.50001e5),
            ("4.7k", 4700.0),
            ("5Meg", 5e6),
            ("100n", 1e-7),
            ("2p", 2e-12),
            ("1m", 1e-3),
            ("9e0", 9.0),
        ] {
            let read = number(text).unwrap_or_else(|| panic!("{text}"));
            assert!(
                (read - value).abs() <= 1e-12 * value.abs(),
                "{text}: {read}"
            );
        }
        assert_eq!(number("abc"), None);
        assert_eq!(number("1x"), None);
    }

    #[test]
    fn a_netlist_is_read_and_what_cannot_be_played_is_refused_by_name() {
        let text = "* A stage\n.model D_SIGNAL D(IS=2.5n N=1.75)\n.subckt OPAMP_AUDIO inp inn vp vn out\n\
                    Rid inp inn 5Meg\nBmid mid 0 V=(V(vp)+V(vn))/2\nG1 mid x inp inn 1m\n\
                    Vhi vp chi 1.9\nDhi x chi D_SIGNAL\nE1 xo 0 x 0 1\nRo xo out 60\n.ends OPAMP_AUDIO\n\
                    V_in in 0 DC 0 AC 1\nV_9V vcc 0 DC 9e0\nR1 in a 1e4\nC1 a 0 1e-8\nL1 a b 2.5e0\n\
                    RV1_lo a w 5.0001e4\nX_U1a p m vcc 0 out OPAMP_AUDIO\nD1 a b D_SIGNAL\nQ1 c b e QN\n\
                    M1 d g s s MN\n.model QN NPN(IS=20f BF=450\n+ RB=120 RE=0.5)\n";
        let deck = Deck::read(
            text,
            &Hints {
                input: "V_in",
                opamps: BTreeSet::from(["X_U1a"]),
            },
        );
        assert_eq!(
            deck.elements[0],
            Element::Source {
                name: "v_in".to_owned(),
                a: "in".to_owned(),
                b: "0".to_owned(),
                volts: 0.0,
                driven: true
            }
        );
        assert!(
            matches!(&deck.elements[1], Element::Source { volts, driven: false, .. } if *volts == 9.0)
        );
        // The op-amp is the elements of its model, named after it, on
        // its own nodes where they are pins and on nodes of its own
        // where they are not.
        let names: Vec<&str> = deck.elements.iter().map(Element::name).collect();
        assert_eq!(
            names,
            [
                "v_in",
                "v_9v",
                "r1",
                "c1",
                "l1",
                "rv1_lo",
                "x_u1a.rid",
                "x_u1a.bmid",
                "x_u1a.g1",
                "x_u1a.vhi",
                "x_u1a.dhi",
                "x_u1a.e1",
                "x_u1a.ro",
                "d1",
                "q1"
            ]
        );
        assert_eq!(
            deck.elements[6],
            Element::Resistor {
                name: "x_u1a.rid".to_owned(),
                a: "p".to_owned(),
                b: "m".to_owned(),
                ohms: 5e6
            }
        );
        assert_eq!(
            deck.elements[7],
            Element::Follower {
                name: "x_u1a.bmid".to_owned(),
                a: "x_u1a.mid".to_owned(),
                b: "0".to_owned(),
                terms: vec![("vcc".to_owned(), 0.5)],
                volts: 0.0
            }
        );
        assert_eq!(
            deck.elements[8],
            Element::Transconductance {
                name: "x_u1a.g1".to_owned(),
                a: "x_u1a.mid".to_owned(),
                b: "x_u1a.x".to_owned(),
                plus: "p".to_owned(),
                minus: "m".to_owned(),
                siemens: 1e-3
            }
        );
        assert!(
            matches!(&deck.elements[9], Element::Source { a, b, volts, driven: false, .. }
                if a == "vcc" && b == "x_u1a.chi" && *volts == 1.9)
        );
        assert_eq!(
            deck.elements[11],
            Element::Follower {
                name: "x_u1a.e1".to_owned(),
                a: "x_u1a.xo".to_owned(),
                b: "0".to_owned(),
                terms: vec![("x_u1a.x".to_owned(), 1.0), ("0".to_owned(), -1.0)],
                volts: 0.0
            }
        );
        assert_eq!(
            deck.elements[13],
            Element::Diode {
                name: "d1".to_owned(),
                a: "a".to_owned(),
                b: "b".to_owned(),
                model: "d_signal".to_owned()
            }
        );
        assert!(
            matches!(&deck.elements[14], Element::Bipolar { c, b, e, model, .. }
            if c == "c" && b == "b" && e == "e" && model == "qn")
        );
        // The model cards, with what continues them.
        assert_eq!(deck.models["d_signal"].kind, "d");
        assert_eq!(deck.models["d_signal"].get("is", 0.0), 2.5e-9);
        assert_eq!(deck.models["d_signal"].get("n", 1.0), 1.75);
        assert_eq!(deck.models["d_signal"].get("rs", 0.0), 0.0);
        assert_eq!(deck.models["qn"].kind, "npn");
        assert_eq!(deck.models["qn"].get("bf", 100.0), 450.0);
        assert_eq!(deck.models["qn"].get("rb", 0.0), 120.0);
        let refused: Vec<&str> = deck.refused.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(refused, ["m1"]);
        assert!(
            deck.refused[0].1.starts_with("a MOSFET: "),
            "{:?}",
            deck.refused
        );
        assert!(deck.ideal.is_empty());
    }

    #[test]
    fn an_op_amp_whose_model_cannot_be_played_is_ideal_and_said_to_be() {
        let text = "V_in in 0 DC 0\nX_U1 p m vcc 0 out OP\nX_T1 a b c TUBE\n\
                    .subckt OP inp inn vp vn out\nM1 out inp inn inn MN\n.ends\n\
                    .subckt TUBE p g k\nB1 p k I=V(g,k)>0?1m:0\n.ends\n";
        let deck = Deck::read(
            text,
            &Hints {
                input: "V_in",
                opamps: BTreeSet::from(["X_U1"]),
            },
        );
        assert_eq!(
            deck.elements[1],
            Element::OpAmp {
                name: "x_u1".to_owned(),
                plus: "p".to_owned(),
                minus: "m".to_owned(),
                out: "out".to_owned()
            }
        );
        assert_eq!(deck.ideal.len(), 1);
        assert!(
            deck.ideal[0]
                .1
                .starts_with("x_u1.m1 of its model op is a MOSFET"),
            "{:?}",
            deck.ideal
        );
        // A subcircuit nobody said is an op-amp is not guessed to be.
        assert_eq!(deck.refused.len(), 1);
        assert!(
            deck.refused[0]
                .1
                .starts_with("a subcircuit: x_t1.b1 of its model tube is"),
            "{:?}",
            deck.refused
        );
    }
}
