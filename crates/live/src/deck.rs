//! A netlist read as the parts the live engine knows. The text is the
//! one `daudio-core` makes for ngspice: an element a line, numbers
//! written out, models and subcircuits at its head.

use std::collections::{BTreeMap, BTreeSet};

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
}

impl Element {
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
            | Self::Jfet { name, .. } => name,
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
}

/// Where a line is read: at the top, or inside a use of a subcircuit,
/// whose own nodes and elements are named after it.
struct Inside<'a> {
    name: &'a str,
    nodes: &'a BTreeMap<String, String>,
}

/// How deep a subcircuit may use another.
const DEPTH: usize = 8;

/// A sum of nodes' voltages each times a number, and a fixed part: what
/// a `B` source's expression must come to for the engine to play it.
#[derive(Debug, Clone, Default, PartialEq)]
struct Sum {
    terms: BTreeMap<String, f64>,
    fixed: f64,
}

impl Sum {
    fn scaled(mut self, by: f64) -> Self {
        self.terms.values_mut().for_each(|x| *x *= by);
        self.fixed *= by;
        self
    }

    fn plus(mut self, other: Self, sign: f64) -> Self {
        for (node, x) in other.terms {
            *self.terms.entry(node).or_insert(0.0) += sign * x;
        }
        self.fixed += sign * other.fixed;
        self
    }
}

/// Reads an expression of voltages, `(V(vp)+V(vn))/2`, as a sum. `None`
/// when it is anything else: a product of two voltages, a function, a
/// current.
struct Expression<'a> {
    text: &'a [u8],
    at: usize,
}

impl Expression<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn sum(&mut self) -> Option<Sum> {
        let mut left = self.product()?;
        while let Some(sign @ (b'+' | b'-')) = self.peek() {
            self.at += 1;
            let right = self.product()?;
            left = left.plus(right, if sign == b'+' { 1.0 } else { -1.0 });
        }
        Some(left)
    }

    fn product(&mut self) -> Option<Sum> {
        let mut left = self.factor()?;
        while let Some(sign @ (b'*' | b'/')) = self.peek() {
            self.at += 1;
            let right = self.factor()?;
            left = match (sign, left.terms.is_empty(), right.terms.is_empty()) {
                (b'*', _, true) => left.scaled(right.fixed),
                (b'*', true, false) => right.scaled(left.fixed),
                (b'/', _, true) if right.fixed != 0.0 => left.scaled(1.0 / right.fixed),
                _ => return None,
            };
        }
        Some(left)
    }

    fn factor(&mut self) -> Option<Sum> {
        match self.peek()? {
            b'-' => {
                self.at += 1;
                Some(self.factor()?.scaled(-1.0))
            }
            b'(' => {
                self.at += 1;
                let inner = self.sum()?;
                (self.peek()? == b')').then(|| self.at += 1)?;
                Some(inner)
            }
            b'v' if self.text.get(self.at + 1) == Some(&b'(') => {
                self.at += 2;
                let end = self.at + self.text[self.at..].iter().position(|c| *c == b')')?;
                let inner = core::str::from_utf8(&self.text[self.at..end]).ok()?;
                self.at = end + 1;
                let mut sum = Sum::default();
                let mut nodes = inner.split(',');
                sum.terms.insert(nodes.next()?.to_owned(), 1.0);
                if let Some(other) = nodes.next() {
                    *sum.terms.entry(other.to_owned()).or_insert(0.0) -= 1.0;
                }
                nodes.next().is_none().then_some(sum)
            }
            _ => {
                let start = self.at;
                while let Some(c) = self.peek() {
                    let exponent = matches!(c, b'+' | b'-')
                        && self.at > start
                        && self.text[self.at - 1] == b'e'
                        && self.text[start..self.at - 1]
                            .iter()
                            .all(|c| c.is_ascii_digit() || *c == b'.');
                    if c.is_ascii_alphanumeric() || c == b'.' || exponent {
                        self.at += 1;
                    } else {
                        break;
                    }
                }
                let fixed = number(core::str::from_utf8(&self.text[start..self.at]).ok()?)?;
                Some(Sum {
                    terms: BTreeMap::new(),
                    fixed,
                })
            }
        }
    }
}

impl Deck {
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
        for line in &joined {
            let lower = line.to_ascii_lowercase();
            if lower.starts_with(".model") {
                deck.card(line);
            } else if lower.starts_with(".subckt") {
                let mut words = lower.split_whitespace().skip(1);
                let name = words.next().unwrap_or_default().to_owned();
                open = Some((
                    name,
                    Subcircuit {
                        pins: words.map(str::to_owned).collect(),
                        lines: Vec::new(),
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
            deck.line(line, hints, &subcircuits, None, 0);
        }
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

    /// Reads one element.
    #[allow(clippy::too_many_lines)]
    fn line(
        &mut self,
        line: &str,
        hints: &Hints<'_>,
        subcircuits: &BTreeMap<String, Subcircuit>,
        inside: Option<&Inside<'_>>,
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
                // `Bmid mid 0 V=(V(vp)+V(vn))/2`.
                let written: String = words[3.min(words.len())..].concat().to_ascii_lowercase();
                let sum = written.strip_prefix("v=").and_then(|text| {
                    let mut expression = Expression {
                        text: text.as_bytes(),
                        at: 0,
                    };
                    let sum = expression.sum()?;
                    (expression.at == text.len()).then_some(sum)
                });
                match (node(1), node(2), sum) {
                    (Some(a), Some(b), Some(sum)) => self.elements.push(Element::Follower {
                        name,
                        a,
                        b,
                        terms: sum
                            .terms
                            .iter()
                            .map(|(node, by)| (named(node), *by))
                            .collect(),
                        volts: sum.fixed,
                    }),
                    _ => self.refused.push((
                        name,
                        "a source set by an expression that is not a sum of voltages: the live \
                         engine does not play one"
                            .to_owned(),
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
                    within.line(line, hints, subcircuits, Some(&scope), depth + 1);
                }
                match within.refused.first() {
                    None => {
                        self.elements.append(&mut within.elements);
                        self.ideal.append(&mut within.ideal);
                    }
                    Some((element, why)) => {
                        let why = format!("{element} of its model {of} is {why}");
                        if !ideal(self, why.clone()) {
                            self.refused.push((name, format!("a subcircuit: {why}")));
                        }
                    }
                }
            }
            Some(letter) => {
                let what = match letter {
                    'm' => "a MOSFET",
                    'k' => "coupled windings",
                    'f' | 'h' => "a source controlled by a current",
                    'i' => "a current source",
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
                terms: vec![("0".to_owned(), 0.5), ("vcc".to_owned(), 0.5)],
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
    fn a_sum_of_voltages_is_read_and_anything_else_is_not() {
        let read = |text: &str| {
            let mut expression = Expression {
                text: text.as_bytes(),
                at: 0,
            };
            let sum = expression.sum()?;
            (expression.at == text.len()).then_some(sum)
        };
        let sum = read("(v(vp)+v(vn))/2").unwrap();
        assert_eq!(sum.fixed, 0.0);
        assert_eq!(sum.terms["vp"], 0.5);
        assert_eq!(sum.terms["vn"], 0.5);
        let sum = read("2*v(a,b)-1.5e-1+3*(v(a)-1)").unwrap();
        assert_eq!((sum.terms["a"], sum.terms["b"]), (5.0, -2.0));
        assert!((sum.fixed + 3.15).abs() < 1e-12);
        for not in [
            "v(a)*v(b)",
            "1/v(a)",
            "exp(v(a))",
            "v(a)+",
            "i(v1)",
            "v(a,b,c)",
        ] {
            assert_eq!(read(not), None, "{not}");
        }
    }

    #[test]
    fn an_op_amp_whose_model_cannot_be_played_is_ideal_and_said_to_be() {
        let text = "V_in in 0 DC 0\nX_U1 p m vcc 0 out OP\nX_T1 a b c TUBE\n\
                    .subckt OP inp inn vp vn out\nM1 out inp inn inn MN\n.ends\n\
                    .subckt TUBE p g k\nB1 p k I=V(g,k)\n.ends\n";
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
