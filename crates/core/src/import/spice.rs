//! Reads a SPICE netlist into parts on nets: resistors, capacitors,
//! inductors and their couplings, diodes, transistors, subcircuit
//! instances and sources, with `.param`, `.model` and `.subckt`. What it
//! cannot take it says, by name and line, and takes the rest.
//!
//! A netlist says less than a circuit file and some things differently,
//! so a few things are recognised: two resistors that a parameter moves
//! against each other are a potentiometer, tightly coupled inductors are
//! a transformer, a source to the ground is a supply or the input. Each
//! of these is said in the notes; none is silent.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;

use super::{Asked, Defined, Draft, Part, Read, listed, ops_of, written};
use crate::models::{Library, ModelKind, pins_of};
use crate::netlist::{COUPLING, HALVES_COUPLING, PRIMARY_LOSS, SECONDARY_LOSS, TRANSFORMER_CORNER};

/// The most text a netlist may be: a circuit of thousands of parts is
/// well under it.
pub const LONGEST: usize = 4 * 1024 * 1024;
/// How deep subcircuits may use each other.
const DEEPEST: usize = 8;
/// The names a net that carries the signal in, and out, usually has.
pub(crate) const INPUTS: [&str; 5] = ["in", "input", "vin", "inp", "sig_in"];
pub(crate) const OUTPUTS: [&str; 6] = ["spk", "speaker", "out", "output", "vout", "outp"];
/// Windings coupled at least this closely are a transformer.
const CLOSE: f64 = 0.95;

/// The number at the head of a text, with SPICE's suffix and any unit
/// after it, and what follows.
fn leading(text: &str) -> Option<(f64, &str)> {
    let bytes = text.as_bytes();
    let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let start = end;
    while bytes
        .get(end)
        .is_some_and(|c| c.is_ascii_digit() || *c == b'.')
    {
        end += 1;
    }
    if end == start {
        return None;
    }
    if bytes
        .get(end)
        .is_some_and(|c| c.eq_ignore_ascii_case(&b'e'))
    {
        let mut after = end + 1;
        if matches!(bytes.get(after), Some(b'+' | b'-')) {
            after += 1;
        }
        if bytes.get(after).is_some_and(u8::is_ascii_digit) {
            while bytes.get(after).is_some_and(u8::is_ascii_digit) {
                after += 1;
            }
            end = after;
        }
    }
    let mantissa: f64 = text[..end].parse().ok()?;
    let rest = &text[end..];
    let lower = rest.to_ascii_lowercase();
    let (scale, used) = if lower.starts_with("meg") {
        (1e6, 3)
    } else if lower.starts_with("mil") {
        (25.4e-6, 3)
    } else if rest.starts_with('µ') {
        (1e-6, 'µ'.len_utf8())
    } else {
        match lower.bytes().next() {
            Some(b't') => (1e12, 1),
            Some(b'g') => (1e9, 1),
            Some(b'k') => (1e3, 1),
            Some(b'm') => (1e-3, 1),
            Some(b'u') => (1e-6, 1),
            Some(b'n') => (1e-9, 1),
            Some(b'p') => (1e-12, 1),
            Some(b'f') => (1e-15, 1),
            _ => (1.0, 0),
        }
    };
    let mut tail = used;
    while rest
        .as_bytes()
        .get(tail)
        .is_some_and(u8::is_ascii_alphabetic)
    {
        tail += 1;
    }
    Some((mantissa * scale, &rest[tail..]))
}

/// A number as SPICE writes one: `4.7k`, `1Meg`, `10uF`, `1e-9`. Its `M`
/// is milli.
pub fn number(text: &str) -> Option<f64> {
    let (value, rest) = leading(text)?;
    rest.is_empty().then_some(value)
}

/// An expression being worked out: `{drive*500k+1}`.
struct Sum<'a> {
    text: &'a str,
    at: usize,
    params: &'a BTreeMap<String, f64>,
    /// The parameters it read.
    used: BTreeSet<String>,
}

impl Sum<'_> {
    fn skip(&mut self) {
        while self.text[self.at..].starts_with(char::is_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, what: &str) -> bool {
        self.skip();
        if self.text[self.at..].starts_with(what) {
            self.at += what.len();
            true
        } else {
            false
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            if self.eat("+") {
                value += self.product()?;
            } else if self.eat("-") {
                value -= self.product()?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.signed()?;
        loop {
            self.skip();
            if self.text[self.at..].starts_with("**") {
                return Some(value);
            }
            if self.eat("*") {
                value *= self.signed()?;
            } else if self.eat("/") {
                value /= self.signed()?;
            } else {
                return Some(value);
            }
        }
    }

    fn signed(&mut self) -> Option<f64> {
        if self.eat("-") {
            return Some(-self.signed()?);
        }
        if self.eat("+") {
            return self.signed();
        }
        let base = self.atom()?;
        if self.eat("**") || self.eat("^") {
            return Some(base.powf(self.signed()?));
        }
        Some(base)
    }

    fn atom(&mut self) -> Option<f64> {
        self.skip();
        let rest = &self.text[self.at..];
        if self.eat("(") {
            let value = self.sum()?;
            return self.eat(")").then_some(value);
        }
        if rest.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
            let (value, after) = leading(rest)?;
            self.at = self.text.len() - after.len();
            return Some(value);
        }
        let length = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        if length == 0 {
            return None;
        }
        let name = rest[..length].to_ascii_lowercase();
        self.at += length;
        if self.eat("(") {
            let mut given = vec![self.sum()?];
            while self.eat(",") {
                given.push(self.sum()?);
            }
            if !self.eat(")") {
                return None;
            }
            return match (name.as_str(), given.as_slice()) {
                ("sqrt", [x]) => Some(x.sqrt()),
                ("abs", [x]) => Some(x.abs()),
                ("exp", [x]) => Some(x.exp()),
                ("ln" | "log", [x]) => Some(x.ln()),
                ("log10", [x]) => Some(x.log10()),
                ("floor", [x]) => Some(x.floor()),
                ("ceil", [x]) => Some(x.ceil()),
                ("min", [x, y]) => Some(x.min(*y)),
                ("max", [x, y]) => Some(x.max(*y)),
                ("pow", [x, y]) => Some(x.powf(*y)),
                ("pwr", [x, y]) => Some(x.abs().powf(*y)),
                _ => None,
            };
        }
        if let Some(value) = self.params.get(&name) {
            self.used.insert(name);
            return Some(*value);
        }
        (name == "pi").then_some(std::f64::consts::PI)
    }
}

/// What an expression comes to with these parameters, and which of them
/// it read.
fn worked(text: &str, params: &BTreeMap<String, f64>) -> Option<(f64, BTreeSet<String>)> {
    let mut sum = Sum {
        text,
        at: 0,
        params,
        used: BTreeSet::new(),
    };
    let value = sum.sum()?;
    sum.skip();
    (sum.at == text.len() && value.is_finite()).then_some((value, sum.used))
}

/// The inside of `{...}` or `'...'`, or the word itself.
fn bare(word: &str) -> &str {
    let word = word.trim();
    word.strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .or_else(|| {
            word.strip_prefix('\'')
                .and_then(|rest| rest.strip_suffix('\''))
        })
        .unwrap_or(word)
}

/// A line's words: spaces, commas and parentheses part them, what is in
/// braces or quotes is one, and `a = b` is `a=b`.
fn words(line: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut word = String::new();
    let (mut depth, mut quoted) = (0_usize, false);
    for c in line.chars() {
        match c {
            '\'' => {
                quoted = !quoted;
                word.push(c);
            }
            '{' if !quoted => {
                depth += 1;
                word.push(c);
            }
            '}' if !quoted => {
                depth = depth.saturating_sub(1);
                word.push(c);
            }
            _ if quoted || depth > 0 => word.push(c),
            _ if c.is_whitespace() || matches!(c, ',' | '(' | ')') => {
                if !word.is_empty() {
                    found.push(std::mem::take(&mut word));
                }
            }
            '=' => {
                if !word.is_empty() {
                    found.push(std::mem::take(&mut word));
                }
                found.push("=".to_owned());
            }
            _ => word.push(c),
        }
    }
    if !word.is_empty() {
        found.push(word);
    }
    let mut joined: Vec<String> = Vec::new();
    let mut rest = found.into_iter().peekable();
    while let Some(word) = rest.next() {
        if word == "=" {
            if let (Some(before), Some(after)) = (joined.last_mut(), rest.peek()) {
                *before = format!("{before}={after}");
                rest.next();
            }
        } else {
            joined.push(word);
        }
    }
    joined
}

/// Where in the file a thing is said: the line it starts on, or, for a
/// netlist that another reader made of a file of another form, what that
/// reader says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    line: usize,
    said: Option<String>,
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.said {
            Some(said) => f.write_str(said),
            None => write!(f, "line {}", self.line),
        }
    }
}

/// One line of the file after its continuations are joined, with where it
/// starts.
#[derive(Debug, Clone)]
struct Line {
    number: Place,
    text: String,
}

/// The title and the lines that say something.
fn lines(text: &str) -> (String, Vec<Line>) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut title = String::new();
    let mut found: Vec<Line> = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let trimmed = raw.trim();
        // The first line is the title, as SPICE reads it, unless it is a
        // command.
        if index == 0 && !trimmed.starts_with('.') {
            title = trimmed.trim_start_matches('*').trim().to_owned();
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('*') {
            continue;
        }
        // What follows a semicolon is a comment, outside braces.
        let mut depth = 0_usize;
        let mut end = trimmed.len();
        for (at, c) in trimmed.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                ';' if depth == 0 => {
                    end = at;
                    break;
                }
                _ => {}
            }
        }
        let said = trimmed[..end].trim();
        if said.is_empty() {
            continue;
        }
        match (said.strip_prefix('+'), found.last_mut()) {
            (Some(more), Some(last)) => {
                last.text.push(' ');
                last.text.push_str(more.trim());
            }
            _ => found.push(Line {
                number: Place {
                    line: index + 1,
                    said: None,
                },
                text: said.to_owned(),
            }),
        }
    }
    (title, found)
}

/// A `.model` of the file.
struct Device {
    /// As the file writes it.
    name: String,
    /// Its SPICE type, in capitals: `NPN`, `D`.
    kind: String,
    text: String,
}

/// A `.subckt` of the file.
struct Sub {
    name: String,
    pins: Vec<String>,
    /// The parameters it may be given, with what each is without.
    defaults: Vec<(String, String)>,
    lines: Vec<Line>,
    text: String,
}

/// An element of the netlist, its subcircuits opened.
#[derive(Debug, Clone)]
struct Element {
    /// As the file names it, with the instances it is inside: `X1.R3`.
    name: String,
    letter: char,
    /// The nets it is on, by our names.
    nodes: Vec<String>,
    value: Option<f64>,
    /// What its value was written as, where that was an expression of the
    /// file's own parameters.
    written: Option<String>,
    /// In capitals.
    model: Option<String>,
    /// A coupling's inductors, by their names, in capitals.
    coils: Vec<String>,
    /// A source's signal: `AC`, `SIN`.
    signal: Option<String>,
    line: Place,
    taken: bool,
}

/// What an element letter is, for saying what was left.
fn what_of(letter: char) -> &'static str {
    match letter {
        'B' => "a behavioural source",
        'E' | 'G' | 'F' | 'H' => "a controlled source",
        'S' | 'W' => "a switch that a voltage or a current works",
        'T' | 'O' | 'U' | 'Y' | 'P' => "a transmission line",
        'A' => "a code model",
        'Z' => "a MESFET",
        _ => "an element this does not know",
    }
}

/// The letters whose elements become parts.
const TAKEN: &str = "RCLKDQJMXVI";

struct Reader<'a> {
    library: &'a Library,
    asked: &'a Asked,
    devices: BTreeMap<String, Device>,
    subs: BTreeMap<String, Sub>,
    /// The file's own parameters.
    params: BTreeMap<String, f64>,
    /// A net's name here, by the node's name in the file, in small letters.
    nets: BTreeMap<String, String>,
    used: BTreeSet<String>,
    elements: Vec<Element>,
    needs: BTreeSet<String>,
    notes: Vec<String>,
    left: Vec<String>,
}

const GROUND: &str = "gnd";

impl Reader<'_> {
    /// Our name for a node of the file.
    fn net(&mut self, node: &str) -> String {
        let lower = node.to_lowercase();
        if lower == "0" || lower == GROUND {
            return GROUND.to_owned();
        }
        if let Some(known) = self.nets.get(&lower) {
            return known.clone();
        }
        let mut name: String = lower
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if name.bytes().all(|c| c.is_ascii_digit()) {
            name = format!("n{name}");
        }
        let mut free = name.clone();
        let mut count = 1;
        while free == GROUND || !self.used.insert(free.clone()) {
            count += 1;
            free = format!("{name}_{count}");
        }
        self.nets.insert(lower, free.clone());
        free
    }

    /// The net a node of the file was given, if it has one.
    fn known(&self, node: &str) -> Option<String> {
        let lower = node.to_lowercase();
        if lower == "0" || lower == GROUND {
            return Some(GROUND.to_owned());
        }
        self.nets.get(&lower).cloned()
    }

    /// Whether a model's name is one that is known from anywhere.
    fn is_model(&self, name: &str) -> bool {
        let upper = name.to_ascii_uppercase();
        self.devices.contains_key(&upper)
            || self.subs.contains_key(&upper)
            || self.library.get(&upper).is_some()
            || self.asked_kind(&upper).is_some()
    }

    fn asked_kind(&self, model: &str) -> Option<&str> {
        self.asked
            .kinds
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(model))
            .map(|(_, kind)| kind.as_str())
    }

    /// Whether a subcircuit of the file is made only of what can be taken
    /// as parts, so that it can be opened where it is used.
    fn plain(&self, name: &str, depth: usize) -> bool {
        let Some(sub) = self.subs.get(name) else {
            return false;
        };
        depth < DEEPEST
            && sub.lines.iter().all(|line| {
                let first = words(&line.text);
                let Some(head) = first.first() else {
                    return true;
                };
                let letter = head.chars().next().unwrap_or(' ').to_ascii_uppercase();
                match letter {
                    '.' => true,
                    'X' => {
                        let model = instance_model(&first).to_ascii_uppercase();
                        self.asked_kind(&model).is_some()
                            || self.library.get(&model).is_some()
                            || self.plain(&model, depth + 1)
                    }
                    _ => TAKEN.contains(letter),
                }
            })
    }

    /// A value's word worked out, and the expression it was if it was one.
    fn value(
        &mut self,
        name: &str,
        line: &Place,
        word: Option<&str>,
        params: &BTreeMap<String, f64>,
        own: bool,
    ) -> Option<(f64, Option<String>)> {
        let Some(word) = word else {
            self.left
                .push(format!("{name} ({line}) has no value, and is left out"));
            return None;
        };
        if let Some(value) = number(word) {
            return Some((value, None));
        }
        let inside = bare(word);
        match worked(inside, params) {
            Some((value, used)) => {
                Some((value, (own && !used.is_empty()).then(|| inside.to_owned())))
            }
            None => {
                self.left.push(format!(
                    "{name} ({line}): its value `{word}` could not be worked out, and it is \
                     left out"
                ));
                None
            }
        }
    }

    /// Reads lines into elements: the file's own, or a subcircuit's where
    /// it is used, under the instance's name with its nodes for the pins.
    fn open(
        &mut self,
        lines: &[Line],
        path: &str,
        pins: &BTreeMap<String, String>,
        params: &BTreeMap<String, f64>,
        depth: usize,
    ) {
        let mut params = params.clone();
        let own = path.is_empty();
        for line in lines {
            let said = words(&line.text);
            let Some(head) = said.first() else { continue };
            let letter = head.chars().next().unwrap_or(' ').to_ascii_uppercase();
            let name = format!("{path}{head}");
            let number_of = line.number.clone();
            if letter == '.' {
                if !own && head.eq_ignore_ascii_case(".param") {
                    for word in &said[1..] {
                        if let Some((key, value)) = word.split_once('=')
                            && let Some((value, _)) = worked(bare(value), &params)
                        {
                            params.insert(key.to_ascii_lowercase(), value);
                        }
                    }
                }
                continue;
            }
            if !TAKEN.contains(letter) {
                self.left.push(format!(
                    "{name} ({number_of}) is {}, which a circuit here has no part for: it \
                     is left out",
                    what_of(letter)
                ));
                continue;
            }
            let node = |reader: &mut Self, word: &str| -> String {
                let lower = word.to_lowercase();
                if own {
                    reader.net(word)
                } else if let Some(outside) = pins.get(&lower) {
                    outside.clone()
                } else if lower == "0" || lower == GROUND {
                    GROUND.to_owned()
                } else {
                    reader.net(&format!("{}{lower}", path.to_lowercase()))
                }
            };
            let mut element = Element {
                name: name.clone(),
                letter,
                nodes: Vec::new(),
                value: None,
                written: None,
                model: None,
                coils: Vec::new(),
                signal: None,
                line: number_of.clone(),
                taken: false,
            };
            let short = |reader: &mut Self| {
                reader.left.push(format!(
                    "{name} ({number_of}) is not whole: `{}`; it is left out",
                    line.text
                ));
            };
            match letter {
                'R' | 'C' | 'L' => {
                    if said.len() < 3 {
                        short(self);
                        continue;
                    }
                    element.nodes = vec![node(self, &said[1]), node(self, &said[2])];
                    let key = format!("{}=", letter.to_ascii_lowercase());
                    let word = said[3..].iter().find_map(|word| {
                        let lower = word.to_ascii_lowercase();
                        match lower.split_once('=') {
                            None => Some(word.as_str()),
                            Some(_) if lower.starts_with(&key) => Some(&word[key.len()..]),
                            Some(_) => None,
                        }
                    });
                    let Some((value, written)) = self.value(&name, &number_of, word, &params, own)
                    else {
                        continue;
                    };
                    element.value = Some(value);
                    element.written = written;
                }
                'K' => {
                    if said.len() < 4 {
                        short(self);
                        continue;
                    }
                    let last = &said[said.len() - 1];
                    let Some((value, _)) =
                        self.value(&name, &number_of, Some(last), &params, false)
                    else {
                        continue;
                    };
                    element.value = Some(value);
                    element.coils = said[1..said.len() - 1]
                        .iter()
                        .map(|coil| format!("{path}{coil}").to_ascii_uppercase())
                        .collect();
                }
                'D' => {
                    if said.len() < 4 {
                        short(self);
                        continue;
                    }
                    element.nodes = vec![node(self, &said[1]), node(self, &said[2])];
                    element.model = Some(said[3].to_ascii_uppercase());
                }
                'Q' | 'J' | 'M' => {
                    if said.len() < 5 {
                        short(self);
                        continue;
                    }
                    element.nodes = (1..4).map(|at| node(self, &said[at])).collect();
                    // A fourth node, the substrate or the body, may come
                    // before the model.
                    let fourth = said.len() > 5
                        && !said[5].contains('=')
                        && number(&said[5]).is_none()
                        && (letter == 'M' || (self.is_model(&said[5]) && !self.is_model(&said[4])));
                    if fourth {
                        let body = node(self, &said[4]);
                        if letter == 'M' && body != element.nodes[2] {
                            self.notes.push(format!(
                                "{name}'s body is on {body} and not on its source: a MOSFET here \
                                 has three pins, its body on its source"
                            ));
                        }
                        element.model = Some(said[5].to_ascii_uppercase());
                    } else {
                        element.model = Some(said[4].to_ascii_uppercase());
                    }
                }
                'X' => {
                    let model = instance_model(&said).to_ascii_uppercase();
                    // The model is the last word before any `key=value`.
                    let count = said
                        .iter()
                        .skip(1)
                        .take_while(|word| {
                            !word.contains('=') && !word.eq_ignore_ascii_case("params:")
                        })
                        .count();
                    if model.is_empty() || count < 2 {
                        short(self);
                        continue;
                    }
                    element.nodes = (1..count).map(|at| node(self, &said[at])).collect();
                    let is_device =
                        self.asked_kind(&model).is_some() || self.library.get(&model).is_some();
                    if !is_device && self.subs.contains_key(&model) {
                        if !self.plain(&model, depth) {
                            self.left.push(format!(
                                "{name} ({number_of}) uses the subcircuit {}, which holds \
                                 what a circuit here has no part for; if it is a model of a \
                                 device, say of which kind ({}=opamp), and it is taken as one",
                                self.subs[&model].name, self.subs[&model].name
                            ));
                            continue;
                        }
                        let sub = &self.subs[&model];
                        if sub.pins.len() != element.nodes.len() {
                            self.left.push(format!(
                                "{name} ({number_of}) gives {} {} nodes, and it has {} \
                                 pins: it is left out",
                                sub.name,
                                element.nodes.len(),
                                sub.pins.len()
                            ));
                            continue;
                        }
                        let inside: BTreeMap<String, String> = sub
                            .pins
                            .iter()
                            .cloned()
                            .zip(element.nodes.iter().cloned())
                            .collect();
                        let mut given = params.clone();
                        let instance: Vec<(String, String)> = said[count + 1..]
                            .iter()
                            .filter_map(|word| word.split_once('='))
                            .map(|(key, value)| (key.to_owned(), value.to_owned()))
                            .collect();
                        for (key, value) in sub.defaults.iter().chain(&instance) {
                            if let Some((value, _)) = worked(bare(value), &params) {
                                given.insert(key.to_ascii_lowercase(), value);
                            }
                        }
                        let lines = sub.lines.clone();
                        self.open(&lines, &format!("{name}."), &inside, &given, depth + 1);
                        continue;
                    }
                    element.model = Some(model);
                }
                _ => {
                    // A source: its steady value, and whether it has a signal.
                    if said.len() < 3 {
                        short(self);
                        continue;
                    }
                    element.nodes = vec![node(self, &said[1]), node(self, &said[2])];
                    let mut at = 3;
                    let mut steady: Option<&str> = None;
                    while at < said.len() {
                        let upper = said[at].to_ascii_uppercase();
                        match upper.as_str() {
                            "DC" => {
                                steady = said.get(at + 1).map(String::as_str);
                                at += 1;
                            }
                            "AC" => {
                                element.signal.get_or_insert_with(|| "AC".to_owned());
                                while said.get(at + 1).is_some_and(|word| number(word).is_some()) {
                                    at += 1;
                                }
                            }
                            "SIN" | "SINE" | "PULSE" | "EXP" | "PWL" | "SFFM" | "AM"
                            | "WAVEFILE" | "TRNOISE" | "TRRANDOM" => {
                                element.signal = Some(upper.clone());
                                break;
                            }
                            _ if steady.is_none() && !upper.contains('=') => {
                                steady = Some(said[at].as_str());
                            }
                            _ => {}
                        }
                        at += 1;
                    }
                    element.value = match steady {
                        None => Some(0.0),
                        Some(word) => {
                            match self.value(&name, &number_of, Some(word), &params, false) {
                                Some((value, _)) => Some(value),
                                None => continue,
                            }
                        }
                    };
                }
            }
            self.elements.push(element);
        }
    }
}

/// The subcircuit an instance line names: the last word before any
/// `key=value`.
fn instance_model(said: &[String]) -> &str {
    said.iter()
        .skip(1)
        .take_while(|word| !word.contains('=') && !word.eq_ignore_ascii_case("params:"))
        .last()
        .map_or("", String::as_str)
}

/// The kind a `.model` of this SPICE type is a model of.
fn kind_of_type(kind: &str, text: &str) -> Option<&'static str> {
    Some(match kind {
        "D" => "diode",
        "NPN" => "npn",
        "PNP" => "pnp",
        "NJF" => "jfet_n",
        "PJF" => "jfet_p",
        "NMOS" => "mosfet_n",
        "PMOS" => "mosfet_p",
        "VDMOS" if text.to_ascii_lowercase().contains("pchan") => "mosfet_p",
        "VDMOS" => "mosfet_n",
        _ => return None,
    })
}

/// The kinds each element letter's model may be a model of.
fn fits(letter: char, kind: &str) -> bool {
    match letter {
        'D' => matches!(kind, "diode" | "led" | "zener"),
        'Q' => matches!(kind, "npn" | "pnp"),
        'J' => matches!(kind, "jfet_n" | "jfet_p"),
        'M' => matches!(kind, "mosfet_n" | "mosfet_p"),
        _ => pins_of(kind).is_some(),
    }
}

/// How a potentiometer's half moves with its parameter.
struct Moves {
    param: String,
    /// Its resistance with the parameter at 0 and at 1.
    ends: [f64; 2],
}

/// Whether a resistor's value goes in a straight line with one parameter
/// that is between 0 and 1, from nearly nothing at one end.
fn moves(written: &str, params: &BTreeMap<String, f64>) -> Option<Moves> {
    let (_, used) = worked(written, params)?;
    let mut found = None;
    for name in used {
        if !(0.0..=1.0).contains(&params[&name]) {
            continue;
        }
        let at = |turn: f64| {
            let mut tried = params.clone();
            tried.insert(name.clone(), turn);
            worked(written, &tried).map(|(value, _)| value)
        };
        let (zero, half, one) = (at(0.0)?, at(0.5)?, at(1.0)?);
        let span = (one - zero).abs();
        if span <= 0.0 {
            continue;
        }
        let straight = (half - (zero + one) / 2.0).abs() <= span * 1e-6;
        let from_nothing = zero.min(one) >= 0.0 && zero.min(one) <= span * 0.01;
        if !straight || !from_nothing || found.is_some() {
            return None;
        }
        found = Some(Moves {
            param: name,
            ends: [zero, one],
        });
    }
    found
}

/// One winding of a transformer to be.
struct Winding {
    /// The end its dot is at, and the other.
    dot: String,
    end: String,
    henries: f64,
    ohms: f64,
    /// The elements it is made of.
    of: Vec<usize>,
}

/// A side of a transformer: its ends, its tap, its whole inductance and
/// resistance.
struct Side {
    first: String,
    tap: Option<String>,
    second: String,
    henries: f64,
    ohms: f64,
}

/// A part with the name it had in the file, before it has a reference.
struct Found {
    /// The element's name in the file; nothing for a part that several
    /// elements make.
    original: String,
    prefix: &'static str,
    /// Whether a letter after the number says which section it is.
    sections: bool,
    part: Part,
}

fn pins(given: &[(&str, &str)]) -> BTreeMap<String, Option<String>> {
    given
        .iter()
        .map(|(pin, net)| ((*pin).to_owned(), Some((*net).to_owned())))
        .collect()
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// What a netlist says, before it is operations.
pub(crate) struct Drafted {
    pub draft: Draft,
    pub models: Vec<Defined>,
    pub definitions: String,
    pub needs: Vec<String>,
    pub notes: Vec<String>,
    pub left: Vec<String>,
    pub names: Vec<(String, String)>,
}

impl Drafted {
    /// The operations that make it, and what there is to say of it.
    pub(crate) fn read(mut self) -> Read {
        let ops = ops_of(&self.draft, &mut self.notes);
        Read {
            name: self.draft.name,
            ops,
            models: self.models,
            definitions: self.definitions,
            needs: self.needs,
            notes: self.notes,
            left: self.left,
            names: self.names,
        }
    }
}

/// Reads a netlist. The library is where a model that the file only
/// names is looked for.
pub fn read(text: &str, library: &Library, asked: &Asked) -> Result<Read, String> {
    Ok(drafted(text, library, asked, &[])?.read())
}

/// Reads a netlist as far as its parts on their nets. `places` says where
/// each line is, for a netlist that was made of a file of another form:
/// the first is the first line's, and an empty one is said as a line.
pub(crate) fn drafted(
    text: &str,
    library: &Library,
    asked: &Asked,
    places: &[String],
) -> Result<Drafted, String> {
    if text.len() > LONGEST {
        return Err(format!(
            "the file is {} bytes, and a netlist is read up to {LONGEST}",
            text.len()
        ));
    }
    if text.contains('\0') {
        return Err("this is not text: a netlist is".to_owned());
    }
    for (model, kind) in &asked.kinds {
        if pins_of(kind).is_none() {
            return Err(format!(
                "`{kind}` is not a kind of component that has a model, so {model} cannot be a \
                 model of one; the kinds are diode, led, zener, npn, pnp, jfet_n, jfet_p, \
                 mosfet_n, mosfet_p, opamp, triode, pentode, rectifier_tube"
            ));
        }
    }
    if let Some(ground) = &asked.ground
        && !(ground == "0" || ground.eq_ignore_ascii_case(GROUND))
    {
        return Err(format!(
            "the ground is said to be {ground}, and a netlist's ground is node 0: every voltage \
             in it is measured from there"
        ));
    }
    let (title, mut all) = lines(text);
    for line in &mut all {
        if let Some(said) = places
            .get(line.number.line - 1)
            .filter(|said| !said.is_empty())
        {
            line.number.said = Some(said.clone());
        }
    }
    let mut reader = Reader {
        library,
        asked,
        devices: BTreeMap::new(),
        subs: BTreeMap::new(),
        params: BTreeMap::new(),
        nets: BTreeMap::new(),
        used: BTreeSet::new(),
        elements: Vec::new(),
        needs: BTreeSet::new(),
        notes: Vec::new(),
        left: Vec::new(),
    };

    // The commands first: the models, the subcircuits and the parameters
    // are known before any element is read.
    let mut own: Vec<Line> = Vec::new();
    let mut inside: Option<Sub> = None;
    let mut definitions = String::new();
    let mut skipped = 0;
    let mut control = false;
    for line in &all {
        let said = words(&line.text);
        let head = said
            .first()
            .map_or(String::new(), |w| w.to_ascii_lowercase());
        if control {
            control = head != ".endc";
            continue;
        }
        if let Some(sub) = &mut inside {
            sub.text.push_str(&line.text);
            sub.text.push('\n');
            if head == ".ends" {
                definitions.push_str(&sub.text);
                let sub = inside.take().expect("it is open");
                reader.subs.insert(sub.name.to_ascii_uppercase(), sub);
                continue;
            }
            if head == ".subckt" {
                return Err(format!(
                    "{}: a subcircuit is defined inside the subcircuit {}, which this does \
                     not read",
                    line.number, sub.name
                ));
            }
            if head != ".model" {
                sub.lines.push(line.clone());
                continue;
            }
        }
        match head.as_str() {
            ".subckt" => {
                let Some(name) = said.get(1) else {
                    return Err(format!("{}: a subcircuit with no name", line.number));
                };
                let mut pins = Vec::new();
                let mut defaults = Vec::new();
                for word in &said[2..] {
                    if word.eq_ignore_ascii_case("params:") {
                        continue;
                    }
                    match word.split_once('=') {
                        Some((key, value)) => defaults.push((key.to_owned(), value.to_owned())),
                        None => pins.push(word.to_lowercase()),
                    }
                }
                inside = Some(Sub {
                    name: name.clone(),
                    pins,
                    defaults,
                    lines: Vec::new(),
                    text: format!("{}\n", line.text),
                });
            }
            ".model" => {
                let (Some(name), Some(kind)) = (said.get(1), said.get(2)) else {
                    reader.left.push(format!(
                        "{}: a model with no name or no type: `{}`",
                        line.number, line.text
                    ));
                    continue;
                };
                if inside.is_none() {
                    definitions.push_str(&line.text);
                    definitions.push('\n');
                }
                reader.devices.insert(
                    name.to_ascii_uppercase(),
                    Device {
                        name: name.clone(),
                        kind: kind.to_ascii_uppercase(),
                        text: line.text.clone(),
                    },
                );
            }
            ".param" | ".params" | ".parameter" => {
                for word in &said[1..] {
                    let Some((key, value)) = word.split_once('=') else {
                        continue;
                    };
                    match worked(bare(value), &reader.params) {
                        Some((value, _)) => {
                            reader.params.insert(key.to_ascii_lowercase(), value);
                        }
                        None => reader.left.push(format!(
                            "{}: the parameter {key} is `{value}`, which could not be \
                             worked out",
                            line.number
                        )),
                    }
                }
            }
            ".include" | ".inc" | ".lib" => reader.left.push(format!(
                "{}: `{}` is not followed: one file is read, and a model it only names is \
                 looked for in the library",
                line.number, line.text
            )),
            ".global" => reader.left.push(format!(
                "{}: `{}` is not taken: a net here is one net by its name everywhere",
                line.number, line.text
            )),
            ".control" => {
                control = true;
                skipped += 1;
            }
            ".end" => break,
            _ if head.starts_with('.') => skipped += 1,
            _ => own.push(line.clone()),
        }
    }
    if let Some(sub) = inside {
        return Err(format!(
            "the subcircuit {} is not closed: there is no `.ends` after it",
            sub.name
        ));
    }
    if skipped > 0 {
        reader.notes.push(format!(
            "{skipped} {} of analyses, options and what to print {} not taken: a circuit here \
             is its parts, and its analyses are said beside it",
            if skipped == 1 { "line" } else { "lines" },
            if skipped == 1 { "is" } else { "are" },
        ));
    }

    let params = reader.params.clone();
    reader.open(&own, "", &BTreeMap::new(), &params, 0);
    let mut elements = std::mem::take(&mut reader.elements);
    if elements.is_empty() {
        return Err(
            "there is no element in this that can be taken: a netlist has a line for each part, \
             as `R1 in out 10k`"
                .to_owned(),
        );
    }
    if !elements
        .iter()
        .any(|element| element.nodes.iter().any(|net| net == GROUND))
    {
        return Err(
            "nothing in this is on node 0: a netlist measures every voltage from it, and so \
             does a circuit here from its ground"
                .to_owned(),
        );
    }

    // Where the circuit meets the world.
    let net_asked = |reader: &Reader, what: &str, node: &Option<String>| match node {
        None => Ok(None),
        Some(node) => reader.known(node).map(Some).ok_or_else(|| {
            format!("there is no node `{node}` in the file for the {what} to be on")
        }),
    };
    let mut input = net_asked(&reader, "input", &asked.input)?;
    let mut output = net_asked(&reader, "output", &asked.output)?;
    let mut supplies: Vec<(String, String, f64)> = Vec::new();
    for element in elements.iter_mut().filter(|e| e.letter == 'V') {
        let (net, sign) = match (element.nodes[0].as_str(), element.nodes[1].as_str()) {
            (GROUND, GROUND) => continue,
            (net, GROUND) => (net.to_owned(), 1.0),
            (GROUND, net) => (net.to_owned(), -1.0),
            _ => continue,
        };
        let volts = sign * element.value.unwrap_or(0.0);
        let drives = match &input {
            Some(known) => *known == net,
            None => element.signal.is_some() && asked.input.is_none(),
        };
        if drives {
            reader.notes.push(format!(
                "{} drives {net}: that is the input{}",
                element.name,
                element
                    .signal
                    .as_ref()
                    .map_or(String::new(), |signal| format!(
                        ", and its signal ({signal}) is not taken: the signal is said with an \
                     analysis"
                    ))
            ));
            input = Some(net);
            element.taken = true;
        } else if element.signal.is_none()
            && volts != 0.0
            && !supplies.iter().any(|supply| supply.1 == net)
        {
            supplies.push((net.clone(), net, volts));
            element.taken = true;
        }
    }
    // By its name, and never a node a supply holds: a file may call a
    // rail `in`.
    let held: BTreeSet<String> = supplies.iter().map(|supply| supply.1.clone()).collect();
    let named = |reader: &Reader, names: &[&str]| {
        names
            .iter()
            .find_map(|name| reader.nets.get(*name).cloned())
            .filter(|net| !held.contains(net))
    };
    if input.is_none() {
        input = named(&reader, &INPUTS);
        match &input {
            Some(net) => reader
                .notes
                .push(format!("the input is taken to be {net}, by its name")),
            None => reader.left.push(
                "no input was found: nothing with a signal drives a node, and none is called \
                 in; say which node it is"
                    .to_owned(),
            ),
        }
    }
    if output.is_none() {
        output = named(&reader, &OUTPUTS).filter(|net| Some(net) != input.as_ref());
        match &output {
            Some(net) => reader
                .notes
                .push(format!("the output is taken to be {net}, by its name")),
            None => reader.left.push(
                "no output was found: no node is called spk or out; say which node it is"
                    .to_owned(),
            ),
        }
    }

    let mut found: Vec<Found> = Vec::new();
    let mut controls: Vec<(String, String, f64)> = Vec::new();
    let mut names: Vec<(String, String)> = Vec::new();

    // Potentiometers: two resistors that one parameter moves against each
    // other about the node they share, or one that it moves alone.
    let moving: Vec<(usize, Moves)> = elements
        .iter()
        .enumerate()
        .filter(|(_, element)| element.letter == 'R')
        .filter_map(|(index, element)| {
            let written = element.written.as_deref()?;
            Some((index, moves(written, &reader.params)?))
        })
        .collect();
    let mut paired: BTreeSet<usize> = BTreeSet::new();
    let mut pots: Vec<(Vec<usize>, [String; 3], f64, String)> = Vec::new();
    for (place, (index, one)) in moving.iter().enumerate() {
        if paired.contains(index) {
            continue;
        }
        let span = (one.ends[1] - one.ends[0]).abs();
        let rises = one.ends[1] > one.ends[0];
        let nodes = elements[*index].nodes.clone();
        let other = moving[place + 1..].iter().find(|(at, two)| {
            let shared = elements[*at]
                .nodes
                .iter()
                .filter(|net| nodes.contains(net))
                .count();
            !paired.contains(at)
                && two.param == one.param
                && (two.ends[1] > two.ends[0]) != rises
                && ((two.ends[1] - two.ends[0]).abs() - span).abs() <= span * 1e-6
                && shared == 1
                && nodes[0] != nodes[1]
        });
        let on = match other {
            Some((at, _)) => {
                let theirs = &elements[*at].nodes;
                let wiper = nodes
                    .iter()
                    .find(|net| theirs.contains(net))
                    .expect("they share one")
                    .clone();
                let mine = nodes.iter().find(|net| **net != wiper).expect("two nodes");
                let far = theirs.iter().find(|net| **net != wiper).expect("two nodes");
                paired.extend([*index, *at]);
                // The half that grows with the turn is between pin 1 and
                // the wiper.
                let ends = if rises {
                    [mine.clone(), wiper, far.clone()]
                } else {
                    [far.clone(), wiper, mine.clone()]
                };
                (vec![*index, *at], ends)
            }
            None => {
                paired.insert(*index);
                let ends = if rises {
                    [nodes[0].clone(), nodes[1].clone(), nodes[1].clone()]
                } else {
                    [nodes[1].clone(), nodes[1].clone(), nodes[0].clone()]
                };
                (vec![*index], ends)
            }
        };
        pots.push((on.0, on.1, span, one.param.clone()));
    }
    for (count, (of, ends, ohms, param)) in pots.iter().enumerate() {
        let reference = format!("RV{}", count + 1);
        let originals: Vec<String> = of.iter().map(|at| elements[*at].name.clone()).collect();
        for at in of {
            elements[*at].taken = true;
        }
        reader.notes.push(format!(
            "{} {} the potentiometer {reference}, {}: the parameter {param} moves {}, and is \
             its setting, {}",
            listed(&originals),
            if originals.len() == 1 { "is" } else { "are" },
            written(*ohms),
            if originals.len() == 1 {
                "it from nothing to that"
            } else {
                "them against each other"
            },
            reader.params[param],
        ));
        for original in originals {
            names.push((original, reference.clone()));
        }
        controls.push((reference.clone(), capital(param), reader.params[param]));
        found.push(Found {
            original: String::new(),
            prefix: "RV",
            sections: false,
            part: Part {
                reference,
                kind: "potentiometer".to_owned(),
                value: Some(written(*ohms)),
                model: None,
                pins: pins(&[("1", &ends[0]), ("2", &ends[1]), ("3", &ends[2])]),
                ..Part::default()
            },
        });
    }
    for element in elements.iter().filter(|e| !e.taken && e.letter != 'K') {
        if let (Some(written_as), Some(value)) = (&element.written, element.value) {
            reader.notes.push(format!(
                "{}'s value, `{written_as}`, is taken as {} with the file's parameters",
                element.name,
                written(value)
            ));
        }
    }

    // Transformers: windings that are coupled closely, each with the
    // resistor in series with it if it has one.
    let mut degree: BTreeMap<String, usize> = BTreeMap::new();
    for element in &elements {
        for net in &element.nodes {
            *degree.entry(net.clone()).or_default() += 1;
        }
    }
    let coil_at: BTreeMap<String, usize> = elements
        .iter()
        .enumerate()
        .filter(|(_, e)| e.letter == 'L')
        .map(|(index, e)| (e.name.to_ascii_uppercase(), index))
        .collect();
    let mut coupled: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut group_of: BTreeMap<usize, usize> = BTreeMap::new();
    let mut couplings: Vec<(usize, Vec<usize>)> = Vec::new();
    for (index, element) in elements.iter().enumerate() {
        if element.letter != 'K' {
            continue;
        }
        let coils: Vec<usize> = element
            .coils
            .iter()
            .filter_map(|coil| coil_at.get(coil).copied())
            .collect();
        if coils.len() != element.coils.len() || coils.len() < 2 {
            reader.left.push(format!(
                "{} ({}) couples {}, and not all of them are inductors of the file: it is \
                 left out",
                element.name,
                element.line,
                listed(&element.coils)
            ));
            continue;
        }
        for (place, first) in coils.iter().enumerate() {
            for second in &coils[place + 1..] {
                coupled.insert(
                    (*first.min(second), *first.max(second)),
                    element.value.unwrap_or(0.0),
                );
            }
        }
        let head = coils
            .iter()
            .filter_map(|coil| group_of.get(coil).copied())
            .min()
            .unwrap_or(coils[0]);
        let moved: Vec<usize> = group_of
            .iter()
            .filter(|(_, group)| coils.iter().any(|coil| group_of.get(coil) == Some(group)))
            .map(|(coil, _)| *coil)
            .collect();
        for coil in moved.iter().chain(&coils) {
            group_of.insert(*coil, head);
        }
        couplings.push((index, coils));
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (coil, group) in &group_of {
        groups.entry(*group).or_default().push(*coil);
    }
    let mut transformers = 0;
    for coils in groups.values() {
        let lines: Vec<usize> = couplings
            .iter()
            .filter(|(_, of)| of.iter().any(|coil| coils.contains(coil)))
            .map(|(index, _)| *index)
            .collect();
        let called: Vec<String> = coils.iter().map(|at| elements[*at].name.clone()).collect();
        let refuse = |reader: &mut Reader, why: &str| {
            reader.left.push(format!(
                "the coupling of {} is not taken, and they are left as inductors: {why}",
                listed(&called)
            ));
        };
        let every = coils.iter().enumerate().all(|(place, first)| {
            coils[place + 1..]
                .iter()
                .all(|second| coupled.get(&(*first, *second)).is_some_and(|k| *k >= CLOSE))
        });
        if !every {
            refuse(
                &mut reader,
                "a transformer here is windings that are each coupled to every other, and \
                 closely (0.95 at least)",
            );
            continue;
        }
        // Each winding, with the resistor in series if a node of it holds
        // nothing else.
        let series = |coil: usize, at: usize| -> Option<(usize, String)> {
            let node = &elements[coil].nodes[at];
            if node == GROUND
                || degree[node] != 2
                || Some(node) == input.as_ref()
                || Some(node) == output.as_ref()
            {
                return None;
            }
            elements.iter().enumerate().find_map(|(index, element)| {
                let other = element.nodes.iter().find(|net| *net != node)?;
                (element.letter == 'R'
                    && !element.taken
                    && element.nodes.len() == 2
                    && element.nodes.contains(node))
                .then(|| (index, other.clone()))
            })
        };
        let windings: Vec<Winding> = coils
            .iter()
            .map(|coil| {
                let nodes = &elements[*coil].nodes;
                let henries = elements[*coil].value.unwrap_or(0.0);
                if let Some((resistor, beyond)) = series(*coil, 1) {
                    Winding {
                        dot: nodes[0].clone(),
                        end: beyond,
                        henries,
                        ohms: elements[resistor].value.unwrap_or(0.0),
                        of: vec![*coil, resistor],
                    }
                } else if let Some((resistor, beyond)) = series(*coil, 0) {
                    Winding {
                        dot: beyond,
                        end: nodes[1].clone(),
                        henries,
                        ohms: elements[resistor].value.unwrap_or(0.0),
                        of: vec![*coil, resistor],
                    }
                } else {
                    Winding {
                        dot: nodes[0].clone(),
                        end: nodes[1].clone(),
                        henries,
                        ohms: 0.0,
                        of: vec![*coil],
                    }
                }
            })
            .collect();
        // Two equal windings end to end, their dots the same way, are the
        // halves of one side.
        let mut halves: Vec<(usize, usize)> = Vec::new();
        for first in 0..windings.len() {
            for second in 0..windings.len() {
                let (a, b) = (&windings[first], &windings[second]);
                if first != second
                    && a.end == b.dot
                    && (a.henries - b.henries).abs() <= a.henries * 0.01
                    && !halves
                        .iter()
                        .any(|(x, y)| [*x, *y].contains(&first) || [*x, *y].contains(&second))
                {
                    halves.push((first, second));
                }
            }
        }
        let single: Vec<usize> = (0..windings.len())
            .filter(|at| !halves.iter().any(|(a, b)| a == at || b == at))
            .collect();
        let mut sides: Vec<(usize, Side)> = Vec::new();
        for (first, second) in &halves {
            let (a, b) = (&windings[*first], &windings[*second]);
            sides.push((
                (*first).min(*second),
                Side {
                    first: a.dot.clone(),
                    tap: Some(a.end.clone()),
                    second: b.end.clone(),
                    henries: 2.0 * (a.henries + b.henries),
                    ohms: a.ohms + b.ohms,
                },
            ));
        }
        for at in &single {
            let winding = &windings[*at];
            sides.push((
                *at,
                Side {
                    first: winding.dot.clone(),
                    tap: None,
                    second: winding.end.clone(),
                    henries: winding.henries,
                    ohms: winding.ohms,
                },
            ));
        }
        sides.sort_by_key(|(at, _)| *at);
        if sides.len() != 2 || sides.iter().any(|(_, side)| side.henries <= 0.0) {
            refuse(
                &mut reader,
                "a transformer here has a primary and a secondary, each in one piece or in two \
                 equal halves about a centre tap",
            );
            continue;
        }
        let (primary, secondary) = (&sides[0].1, &sides[1].1);
        let round = |value: f64, figures: i32| {
            let scale = 10_f64.powi(figures - 1 - value.abs().log10().floor() as i32);
            (value * scale).round() / scale
        };
        // A file of coils says no impedance: the one written is what a
        // primary of this inductance is taken to be made for, and only
        // its ratio to the secondary's is the circuit's.
        let impedance = round(primary.henries * TAU * TRANSFORMER_CORNER, 3);
        let reflected = round(impedance * secondary.henries / primary.henries, 3);
        transformers += 1;
        let reference = format!("T{transformers}");
        let mut on = vec![
            ("p1", primary.first.as_str()),
            ("p2", primary.second.as_str()),
            ("s1", secondary.first.as_str()),
            ("s2", secondary.second.as_str()),
        ];
        if let Some(tap) = &primary.tap {
            on.push(("pct", tap));
        }
        if let Some(tap) = &secondary.tap {
            on.push(("sct", tap));
        }
        // What the file says of the part itself is written into its
        // value, so that it is here what it is there: a winding's
        // resistance and a coupling that are not what a value that says
        // nothing is given.
        let mut stated = Vec::new();
        for (key, has, given) in [
            ("rp", primary.ohms, impedance * PRIMARY_LOSS),
            ("rs", secondary.ohms, reflected * SECONDARY_LOSS),
        ] {
            if (has - given).abs() > given * 0.005 {
                stated.push(format!("{key}={}", written(has)));
            }
        }
        let own_of = |winding: usize| windings[winding].of[0];
        // The halves of a side, and its sides: the loosest and the
        // tightest of each, where the file couples them.
        let mut coupling = [[1.0_f64, 0.0], [1.0, 0.0]];
        for (place, first) in coils.iter().enumerate() {
            for second in &coils[place + 1..] {
                let same = halves.iter().any(|(a, b)| {
                    [own_of(*a), own_of(*b)] == [*first, *second]
                        || [own_of(*b), own_of(*a)] == [*first, *second]
                });
                let k = coupled[&(*first, *second)];
                let slot = usize::from(!same);
                coupling[slot] = [coupling[slot][0].min(k), coupling[slot][1].max(k)];
            }
        }
        let mut differs = Vec::new();
        for (slot, key, given, what) in [
            (1, "k", COUPLING, "its sides are"),
            (0, "kh", HALVES_COUPLING, "the halves of a side are"),
        ] {
            let [loosest, tightest] = coupling[slot];
            if tightest == 0.0 {
                continue;
            }
            if (loosest - given).abs() > 1e-9 {
                stated.push(format!("{key}={loosest}"));
            }
            // One figure for all of a kind is all a value holds.
            if tightest - loosest > 1e-9 {
                differs.push(format!(
                    "{what} coupled by {loosest} here, the loosest of the file's, which has up \
                     to {tightest}"
                ));
            }
        }
        let part = Part {
            reference: reference.clone(),
            kind: "transformer".to_owned(),
            value: Some(
                [format!(
                    "{}:{} {}H",
                    written(impedance),
                    written(reflected),
                    written(round(primary.henries, 4))
                )]
                .into_iter()
                .chain(stated)
                .collect::<Vec<_>>()
                .join(" "),
            ),
            model: None,
            pins: pins(&on),
            ..Part::default()
        };
        let mut made_of: Vec<usize> = windings.iter().flat_map(|w| w.of.clone()).collect();
        made_of.extend(&lines);
        made_of.sort_unstable();
        let originals: Vec<String> = made_of
            .iter()
            .map(|at| elements[*at].name.clone())
            .collect();
        reader.notes.push(format!(
            "{} are the transformer {reference}, {}{}",
            listed(&originals),
            part.value.as_deref().unwrap_or_default(),
            if differs.is_empty() {
                String::new()
            } else {
                format!(": {}", differs.join("; "))
            }
        ));
        for at in made_of {
            elements[at].taken = true;
            names.push((elements[at].name.clone(), reference.clone()));
        }
        found.push(Found {
            original: String::new(),
            prefix: "T",
            sections: false,
            part,
        });
    }
    for element in elements.iter_mut().filter(|e| e.letter == 'K') {
        element.taken = true;
    }

    // Everything else is a part of its own.
    let mut models: Vec<Defined> = Vec::new();
    for element in elements.iter().filter(|element| !element.taken) {
        let name = &element.name;
        let nodes = &element.nodes;
        let two = |kind: &str, first: &str, second: &str, value: Option<String>| Part {
            reference: String::new(),
            kind: kind.to_owned(),
            value,
            model: None,
            pins: pins(&[(first, &nodes[0]), (second, &nodes[1])]),
            ..Part::default()
        };
        let value = element.value.map(written);
        let (prefix, sections, part) = match element.letter {
            'R' => ("R", false, two("resistor", "1", "2", value)),
            'C' => ("C", false, two("capacitor", "1", "2", value)),
            'L' => ("L", false, two("inductor", "1", "2", value)),
            'V' => {
                if element.signal.is_some() {
                    reader.notes.push(format!(
                        "{name} is taken as a steady source of {} V: its signal is not taken",
                        value.as_deref().unwrap_or("0")
                    ));
                }
                ("VS", false, two("voltage_source", "+", "-", value))
            }
            'I' => {
                if element.signal.is_some() {
                    reader.notes.push(format!(
                        "{name} is taken as a steady source of {} A: its signal is not taken",
                        value.as_deref().unwrap_or("0")
                    ));
                }
                ("IS", false, two("current_source", "+", "-", value))
            }
            letter => {
                let model = element.model.clone().unwrap_or_default();
                let in_library = reader.library.get(&model);
                let device = reader.devices.get(&model);
                let sub = reader.subs.get(&model);
                // Which kind of component it is, and what settles that.
                let kind: Option<String> = reader
                    .asked_kind(&model)
                    .map(str::to_owned)
                    .or_else(|| {
                        let known = in_library?;
                        known.about.kinds.first().cloned().or(match &known.kind {
                            ModelKind::Device(kind) => {
                                kind_of_type(kind, &known.text).map(str::to_owned)
                            }
                            ModelKind::Subcircuit(_) => None,
                        })
                    })
                    .or_else(|| {
                        let device = device?;
                        kind_of_type(&device.kind, &device.text).map(str::to_owned)
                    })
                    // A diode is one whatever its model turns out to be.
                    .or_else(|| (letter == 'D').then(|| "diode".to_owned()));
                let written_as = in_library
                    .map(|known| known.name.clone())
                    .or_else(|| device.map(|device| device.name.clone()))
                    .or_else(|| sub.map(|sub| sub.name.clone()))
                    .unwrap_or_else(|| model.clone());
                let Some(kind) = kind else {
                    if in_library.is_none() && device.is_none() && sub.is_none() {
                        reader.needs.insert(written_as.clone());
                    }
                    reader.left.push(format!(
                        "{name} ({}) names the model {written_as}{}, and nothing says \
                         what kind of component that is a model of: it is left out; say the \
                         kind ({written_as}={})",
                        element.line,
                        if in_library.is_none() && device.is_none() && sub.is_none() {
                            ", which is neither in the file nor in the library"
                        } else {
                            ""
                        },
                        match letter {
                            'D' => "diode",
                            'Q' => "npn",
                            'J' => "jfet_n",
                            'M' => "mosfet_n",
                            _ => "opamp",
                        }
                    ));
                    continue;
                };
                if !fits(letter, &kind) {
                    reader.left.push(format!(
                        "{name} ({}) is written as {} and its model {written_as} is of {}: \
                         it is left out",
                        element.line,
                        match letter {
                            'D' => "a diode",
                            'Q' => "a bipolar transistor",
                            'J' => "a JFET",
                            'M' => "a MOSFET",
                            _ => "a subcircuit",
                        },
                        kind.replace('_', " ")
                    ));
                    continue;
                }
                // The component's pin each node is on.
                let order: Vec<String> = in_library
                    .and_then(|known| known.pins.clone())
                    .unwrap_or_else(|| {
                        pins_of(&kind)
                            .unwrap_or_default()
                            .iter()
                            .map(|pin| (*pin).to_owned())
                            .collect()
                    });
                if order.len() != nodes.len() {
                    reader.left.push(format!(
                        "{name} ({}) is on {} nodes, and a model of {} has {} pins ({}): it \
                         is left out",
                        element.line,
                        nodes.len(),
                        kind.replace('_', " "),
                        order.len(),
                        order.join(", ")
                    ));
                    continue;
                }
                let mut on = BTreeMap::new();
                for (pin, net) in order.iter().zip(nodes) {
                    if pin == "0" {
                        if net != GROUND {
                            reader.notes.push(format!(
                                "{name} has a pin of {written_as} on {net} that the library's \
                                 model holds at the ground"
                            ));
                        }
                        continue;
                    }
                    on.insert(pin.clone(), Some(net.clone()));
                }
                if in_library.is_none() {
                    if device.is_some() || sub.is_some() {
                        if !models.iter().any(|defined| defined.name == written_as) {
                            models.push(Defined {
                                name: written_as.clone(),
                                kind: kind.clone(),
                            });
                        }
                    } else {
                        reader.needs.insert(written_as.clone());
                    }
                } else if device.is_some() || sub.is_some() {
                    reader.notes.push(format!(
                        "the file's own {written_as} is not taken: the library has a model of \
                         that name, and {name} uses it"
                    ));
                }
                let (prefix, sections) = match kind.as_str() {
                    "diode" | "led" | "zener" => ("D", false),
                    "opamp" => ("U", true),
                    "triode" | "pentode" | "rectifier_tube" => ("V", true),
                    _ => ("Q", false),
                };
                (
                    prefix,
                    sections,
                    Part {
                        reference: String::new(),
                        kind,
                        value: None,
                        model: Some(written_as),
                        pins: on,
                        ..Part::default()
                    },
                )
            }
        };
        found.push(Found {
            original: name.clone(),
            prefix,
            sections,
            part,
        });
    }
    reader.notes.sort();
    reader.notes.dedup();

    // References: the file's own name where it is one, and the next free
    // number where it is not.
    let mut taken: BTreeSet<String> = found
        .iter()
        .map(|found| found.part.reference.clone())
        .filter(|reference| !reference.is_empty())
        .collect();
    let mut highest: BTreeMap<&str, u64> = BTreeMap::new();
    let kept = |found: &Found| -> Option<(String, u64)> {
        let upper = found.original.to_ascii_uppercase();
        let name = upper
            .strip_prefix('X')
            .filter(|_| found.sections)
            .unwrap_or(&upper);
        let rest = name.strip_prefix(found.prefix)?;
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let number: u64 = rest[..digits].parse().ok()?;
        let section = &rest[digits..];
        let fits = section.is_empty()
            || (found.sections
                && section.len() == 1
                && section.bytes().all(|c| c.is_ascii_uppercase()));
        fits.then(|| {
            (
                format!("{}{number}{}", found.prefix, section.to_ascii_lowercase()),
                number,
            )
        })
    };
    for found in &mut found {
        if !found.part.reference.is_empty() {
            continue;
        }
        if let Some((reference, number)) = kept(found)
            && taken.insert(reference.clone())
        {
            let top = highest.entry(found.prefix).or_default();
            *top = (*top).max(number);
            found.part.reference = reference;
        }
    }
    for found in &mut found {
        if !found.part.reference.is_empty() {
            continue;
        }
        let top = highest.entry(found.prefix).or_default();
        loop {
            *top += 1;
            let reference = format!("{}{top}", found.prefix);
            if taken.insert(reference.clone()) {
                found.part.reference = reference;
                break;
            }
        }
        names.push((found.original.clone(), found.part.reference.clone()));
    }
    let name = asked
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| {
            let short = title
                .split_once(": ")
                .map_or(title.as_str(), |(head, _)| head)
                .trim_end_matches('.');
            if short.is_empty() {
                "Imported circuit".to_owned()
            } else {
                short.to_owned()
            }
        });
    let description = if title.is_empty() {
        "Read from a SPICE netlist.".to_owned()
    } else {
        format!(
            "{}{} Read from a SPICE netlist.",
            title,
            if title.ends_with('.') { "" } else { "." }
        )
    };
    let draft = Draft {
        name,
        description,
        parts: found
            .into_iter()
            .map(|found| {
                let mut part = found.part;
                part.from = if found.original.is_empty() {
                    names
                        .iter()
                        .filter(|(_, reference)| *reference == part.reference)
                        .map(|(original, _)| original.clone())
                        .collect()
                } else {
                    vec![found.original]
                };
                part
            })
            .collect(),
        controls,
        supplies,
        rails: Vec::new(),
        input,
        output,
        ground: GROUND.to_owned(),
        ports: BTreeMap::new(),
        sheets: Vec::new(),
    };
    let notes = std::mem::take(&mut reader.notes);
    let needs = reader
        .needs
        .iter()
        .map(|model| {
            format!(
                "{model} is named and is neither in the file nor in the library: find its \
                 model and bring it in"
            )
        })
        .collect();
    Ok(Drafted {
        draft,
        models,
        definitions,
        needs,
        notes,
        left: reader.left,
        names,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_as_spice_writes_them() {
        for (text, value) in [
            ("4.7k", 4.7e3),
            ("1Meg", 1e6),
            ("1MEG", 1e6),
            ("1m", 1e-3),
            ("1M", 1e-3),
            ("10uF", 1e-5),
            ("47µ", 47e-6),
            ("1e-9", 1e-9),
            ("2.5E3", 2.5e3),
            ("100", 100.0),
            ("5V", 5.0),
            ("-46", -46.0),
            ("1f", 1e-15),
            ("22nF", 22e-9),
            ("3kOhm", 3e3),
            (".5", 0.5),
        ] {
            let got = number(text).unwrap_or(f64::NAN);
            assert!((got - value).abs() <= value.abs() * 1e-12, "{text}: {got}");
        }
        for text in ["", "k", "abc", "1k2", "{x}", "1 k"] {
            assert_eq!(number(text), None, "{text}");
        }
    }

    #[test]
    fn expressions_are_worked_out_with_the_parameters() {
        let params: BTreeMap<String, f64> =
            [("drive".to_owned(), 0.5), ("tone".to_owned(), 0.25)].into();
        let value = |text: &str| worked(text, &params).map(|(value, _)| value);
        assert_eq!(value("drive*500k+1"), Some(250_001.0));
        assert_eq!(value("(1-tone)*20k+1"), Some(15_001.0));
        assert_eq!(value("2**3"), Some(8.0));
        assert_eq!(value("-2^2"), Some(-4.0));
        assert_eq!(value("max(1, 2) + sqrt(16)/2"), Some(4.0));
        assert_eq!(value("1k/4"), Some(250.0));
        assert_eq!(value("DRIVE"), Some(0.5));
        assert_eq!(value("volume"), None);
        assert_eq!(value("1 +"), None);
        assert_eq!(value("system(1)"), None);
        let (_, used) = worked("drive*tone", &params).unwrap();
        assert_eq!(used.len(), 2);
    }

    #[test]
    fn a_line_is_its_words() {
        assert_eq!(
            words("R1 a b {x * 2} tc = 0.1"),
            ["R1", "a", "b", "{x * 2}", "tc=0.1"]
        );
        assert_eq!(
            words("V1 in 0 DC 0 AC 1 SIN(0 1 1k)"),
            ["V1", "in", "0", "DC", "0", "AC", "1", "SIN", "0", "1", "1k"]
        );
        let (title, found) = lines("A title\n* a comment\nR1 a b\n+ 10k ; said after\n\n.end\n");
        assert_eq!(title, "A title");
        assert_eq!(found.len(), 2);
        assert_eq!(
            (found[0].number.line, found[0].text.as_str()),
            (3, "R1 a b 10k")
        );
    }
}
