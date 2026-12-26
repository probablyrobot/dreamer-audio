//! Reading an LTspice schematic (`.asc`). A schematic is symbols at
//! places, wires between points, flags that name a net and texts that
//! are directives; what it means is the netlist LTspice would make of
//! it. So that netlist is made here, in the way LTspice makes it, and
//! read by the netlist's reader: what a schematic says is taken, refused
//! and recognised exactly as a netlist's is. What a schematic has and a
//! netlist has not is where its parts are, and that is kept: each part
//! is put where the file has it, turned the way the file turns it.
//!
//! The pins of LTspice's own symbols are in `KNOWN`. A symbol that is
//! not there is somebody's own, and its pins are in its `.asy` file:
//! that file is read, as data, when it is given.

use std::collections::{BTreeMap, BTreeSet};

use super::spice::{self, LONGEST};
use super::{Asked, Read, listed};
use crate::models::Library;
use crate::symbol::{rotated, symbol_for};

/// How many of LTspice's units one unit of our grid stands for. Its
/// resistor is 80 long and ours 6, its transistor 96 tall and ours 4:
/// at 10 a part of ours is never longer than theirs, so what did not
/// touch there does not touch here.
const SCALE: f64 = 8.0;
/// How far beside the drawing its input and its output are put.
const BESIDE: i32 = 8;
/// The most symbols and the most wires a schematic is read with.
const MOST: usize = 5000;

/// The pins of a symbol, in the order a netlist has them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shape {
    /// What kind of element it is: `R`, `QN`, `X`.
    prefix: String,
    pins: Vec<[i32; 2]>,
    /// What the symbol says where an instance says nothing.
    value: String,
    value2: String,
    model: String,
    line: String,
    line2: String,
}

/// The symbols somebody gave with a schematic, by their names in small
/// letters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Symbols(BTreeMap<String, Shape>);

impl Symbols {
    /// Reads one symbol file. `name` is the file's name without its
    /// ending: the name a schematic uses it by.
    pub fn add(&mut self, name: &str, text: &str) -> Result<(), String> {
        if text.len() > LONGEST {
            return Err(format!(
                "the symbol {name} is {} bytes, and one is read up to {LONGEST}",
                text.len()
            ));
        }
        let mut shape = Shape::default();
        let mut pins: Vec<([i32; 2], Option<usize>)> = Vec::new();
        for line in text.lines() {
            let said: Vec<&str> = line.split_whitespace().collect();
            let rest = |from: usize| said.get(from..).unwrap_or_default().join(" ");
            match said.first().copied() {
                Some("SymbolType") if said.get(1) == Some(&"BLOCK") => {
                    return Err(format!(
                        "the symbol {name} stands for another sheet of a hierarchy, and one \
                         sheet is read"
                    ));
                }
                Some("PIN") => {
                    let at = |word: usize| said.get(word).and_then(|w| w.parse::<i32>().ok());
                    match (at(1), at(2)) {
                        (Some(x), Some(y)) => pins.push(([x, y], None)),
                        _ => return Err(format!("the symbol {name} has a pin with no place")),
                    }
                }
                Some("PINATTR") if said.get(1) == Some(&"SpiceOrder") => {
                    if let (Some(last), Some(order)) =
                        (pins.last_mut(), said.get(2).and_then(|w| w.parse().ok()))
                    {
                        last.1 = Some(order);
                    }
                }
                Some("SYMATTR") => match said.get(1).copied() {
                    Some("Prefix") => shape.prefix = rest(2),
                    Some("Value") => shape.value = rest(2),
                    Some("Value2") => shape.value2 = rest(2),
                    Some("SpiceModel") => shape.model = rest(2),
                    Some("SpiceLine") => shape.line = rest(2),
                    Some("SpiceLine2") => shape.line2 = rest(2),
                    _ => {}
                },
                _ => {}
            }
        }
        if shape.prefix.is_empty() {
            return Err(format!(
                "the symbol {name} has no Prefix: it does not say what kind of element it is"
            ));
        }
        // A pin with no order is drawn and is not in the netlist.
        let mut ordered: Vec<([i32; 2], usize)> = pins
            .into_iter()
            .filter_map(|(at, order)| order.map(|order| (at, order)))
            .collect();
        ordered.sort_by_key(|pin| pin.1);
        if ordered.is_empty() {
            return Err(format!(
                "the symbol {name} has no pin with a SpiceOrder: nothing says what it joins"
            ));
        }
        shape.pins = ordered.into_iter().map(|pin| pin.0).collect();
        self.0.insert(name.to_lowercase(), shape);
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The pins of the symbols that come with LTspice and that an audio
/// circuit is drawn with: the name, the prefix, the value the symbol has
/// where none is given, and each pin in the netlist's order. Read from
/// the symbol files of LTspice 26.2.1 on 2026-12-26; these are where a
/// wire has to end, and nothing of a symbol's drawing is here.
const KNOWN: [(&str, &str, &str, &[[i32; 2]]); 53] = [
    ("res", "R", "R", &[[16, 16], [16, 96]]),
    ("res2", "R", "R", &[[16, 0], [16, 64]]),
    ("misc/europeanresistor", "R", "R", &[[16, 16], [16, 96]]),
    ("cap", "C", "C", &[[16, 0], [16, 64]]),
    ("polcap", "C", "C", &[[16, 0], [16, 64]]),
    ("misc/europeancap", "C", "C", &[[16, 0], [16, 64]]),
    ("misc/europeanpolcap", "C", "C", &[[16, 0], [16, 64]]),
    ("ind", "L", "L", &[[16, 16], [16, 96]]),
    ("ind2", "L", "L", &[[16, 16], [16, 96]]),
    ("ferritebead", "L", "", &[[0, -32], [0, 32]]),
    ("diode", "D", "D", &[[16, 0], [16, 64]]),
    ("zener", "D", "D", &[[16, 0], [16, 64]]),
    ("schottky", "D", "D", &[[16, 0], [16, 64]]),
    ("varactor", "D", "D", &[[16, 0], [16, 64]]),
    ("led", "D", "D", &[[16, 0], [16, 64]]),
    ("tvsdiode", "D", "D", &[[16, 0], [16, 64]]),
    ("npn", "QN", "NPN", &[[64, 0], [0, 48], [64, 96]]),
    ("npn2", "QN", "NPN", &[[64, 0], [0, 48], [64, 96]]),
    ("npn3", "QN", "NPN", &[[64, 0], [0, 48], [64, 96]]),
    ("npn4", "QN", "NPN", &[[64, 0], [0, 48], [64, 96], [64, 48]]),
    ("pnp", "QP", "PNP", &[[64, 0], [0, 48], [64, 96]]),
    ("pnp2", "QP", "PNP", &[[64, 0], [0, 48], [64, 96]]),
    ("pnp4", "QP", "PNP", &[[64, 0], [0, 48], [64, 96], [64, 48]]),
    (
        "lpnp",
        "QP",
        "LPNP",
        &[[64, 0], [0, 48], [64, 96], [64, 48]],
    ),
    ("njf", "JN", "NJF", &[[48, 0], [0, 64], [48, 96]]),
    ("pjf", "JP", "PJF", &[[48, 0], [0, 64], [48, 96]]),
    ("nmos", "MN", "NMOS", &[[48, 0], [0, 80], [48, 96]]),
    ("pmos", "MP", "PMOS", &[[48, 0], [0, 80], [48, 96]]),
    (
        "nmos4",
        "MN",
        "NMOS",
        &[[48, 0], [0, 80], [48, 96], [48, 48]],
    ),
    (
        "pmos4",
        "MP",
        "PMOS",
        &[[48, 0], [0, 80], [48, 96], [48, 48]],
    ),
    ("voltage", "V", "V", &[[0, 16], [0, 96]]),
    ("misc/battery", "V", "V", &[[0, 16], [0, 96]]),
    ("misc/cell", "V", "V", &[[0, 0], [0, 64]]),
    ("misc/signal", "V", "SINE(0 1 1K)", &[[0, 16], [0, 96]]),
    ("current", "I", "I", &[[0, 0], [0, 80]]),
    ("bv", "B", "V=F(...)", &[[0, 16], [0, 96]]),
    ("bi", "B", "I=F(...)", &[[0, 0], [0, 80]]),
    ("bi2", "B", "I=F(...)", &[[0, 80], [0, 0]]),
    ("e", "E", "E", &[[0, 16], [0, 96], [-48, 32], [-48, 80]]),
    ("e2", "E", "E", &[[0, 16], [0, 96], [-48, 80], [-48, 32]]),
    ("g", "G", "G", &[[0, 96], [0, 16], [-48, 32], [-48, 80]]),
    ("g2", "G", "G", &[[0, 96], [0, 16], [-48, 80], [-48, 32]]),
    ("f", "F", "F", &[[0, 0], [0, 80]]),
    ("h", "H", "H", &[[0, 16], [0, 96]]),
    ("sw", "S", "SW", &[[0, 16], [0, 96], [-48, 80], [-48, 32]]),
    ("csw", "W", "CSW", &[[0, 0], [0, 80]]),
    (
        "tline",
        "T",
        "Td=50n Z0=50",
        &[[-48, -16], [-48, 16], [48, -16], [48, 16]],
    ),
    (
        "misc/triode",
        "X",
        "Triode",
        &[[0, -48], [-48, 0], [-32, 48]],
    ),
    (
        "misc/tetrode",
        "X",
        "Tetrode",
        &[[0, -48], [48, 0], [-48, 16], [-32, 64]],
    ),
    (
        "misc/pentode",
        "X",
        "Pentrode",
        &[[-32, 64], [-48, 16], [48, 0], [-48, -16], [0, -64]],
    ),
    (
        "opamps/opamp",
        "X",
        "opamp",
        &[[-32, 48], [-32, 80], [32, 64]],
    ),
    (
        "opamps/opamp2",
        "X",
        "opamp2",
        &[[-32, 80], [-32, 48], [0, 32], [0, 96], [32, 64]],
    ),
    (
        "opamps/universalopamp2",
        "X",
        "",
        &[[-32, 16], [-32, -16], [0, -32], [0, 32], [32, 0]],
    ),
];

/// A symbol's name as it is looked up: small letters, and `/` between a
/// directory and a name however many `\` the file has there.
fn plain(symbol: &str) -> String {
    symbol
        .split(['\\', '/'])
        .filter(|piece| !piece.is_empty())
        .collect::<Vec<_>>()
        .join("/")
        .to_lowercase()
}

fn shape_of(symbol: &str, given: &Symbols) -> Option<Shape> {
    let name = plain(symbol);
    let last = name.rsplit('/').next().unwrap_or(&name);
    if let Some(shape) = given.0.get(&name).or_else(|| given.0.get(last)) {
        return Some(shape.clone());
    }
    let (_, prefix, value, pins) = KNOWN.iter().find(|known| known.0 == name)?;
    Some(Shape {
        prefix: (*prefix).to_owned(),
        pins: pins.to_vec(),
        value: (*value).to_owned(),
        model: if name == "opamps/universalopamp2" {
            "level2".to_owned()
        } else {
            String::new()
        },
        ..Shape::default()
    })
}

/// The kind of component a symbol says its model is a model of, where
/// it says: a transistor's symbol says which way it conducts, and a
/// netlist's letter does not. A symbol whose pins are in another order
/// than a model of its kind has here (the pentode's) says nothing.
fn kind_said(symbol: &str, prefix: &str) -> Option<&'static str> {
    match plain(symbol).as_str() {
        "zener" => return Some("zener"),
        "led" => return Some("led"),
        "diode" | "schottky" | "varactor" | "tvsdiode" => return Some("diode"),
        "misc/triode" => return Some("triode"),
        "opamps/opamp2" | "opamps/universalopamp2" => return Some("opamp"),
        _ => {}
    }
    match prefix.to_ascii_uppercase().as_str() {
        "QN" => Some("npn"),
        "QP" => Some("pnp"),
        "JN" => Some("jfet_n"),
        "JP" => Some("jfet_p"),
        "MN" => Some("mosfet_n"),
        "MP" => Some("mosfet_p"),
        _ => None,
    }
}

/// The text of a file as LTspice may have written it: sixteen-bit
/// characters, with or without their mark, or one byte each. A micro
/// sign is the `u` it stands for.
pub fn text_of(bytes: &[u8]) -> String {
    let wide = bytes.starts_with(&[0xff, 0xfe])
        || (bytes.len() >= 4 && bytes[1] == 0 && bytes[3] == 0 && bytes[0] != 0);
    let text: String = if wide {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            // One byte a character: the Latin-1 that older versions wrote.
            Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
        }
    };
    text.trim_start_matches('\u{feff}')
        .chars()
        .map(|c| if matches!(c, 'µ' | 'μ') { 'u' } else { c })
        .collect()
}

/// A point of a symbol as the schematic turns it: `R90` is a quarter
/// turn clockwise as it is seen, and `M` mirrors left to right first.
fn turned(point: [i32; 2], turn: &str) -> Option<[i32; 2]> {
    let (mirror, degrees) = match turn.split_at_checked(1)? {
        ("R", degrees) => (false, degrees),
        ("M", degrees) => (true, degrees),
        _ => return None,
    };
    let [x, y] = if mirror { [-point[0], point[1]] } else { point };
    Some(match degrees {
        "0" => [x, y],
        "90" => [-y, x],
        "180" => [-x, -y],
        "270" => [y, -x],
        _ => return None,
    })
}

/// A value as LTspice lets it be written with its prefix in the place
/// of the point: `4k7` is `4.7k`.
fn pointed(value: &str) -> String {
    let bytes = value.as_bytes();
    let whole = bytes.iter().take_while(|c| c.is_ascii_digit()).count();
    let after = bytes[whole..]
        .iter()
        .skip(1)
        .take_while(|c| c.is_ascii_digit())
        .count();
    let prefixed = bytes
        .get(whole)
        .is_some_and(|c| b"kKmMuUnNpPgGrR".contains(c));
    if whole > 0 && prefixed && after > 0 && whole + 1 + after == bytes.len() {
        let prefix = match bytes[whole] {
            b'r' | b'R' => String::new(),
            other => char::from(other).to_string(),
        };
        format!(
            "{}.{}{prefix}",
            &value[..whole],
            &value[whole + 1..whole + 1 + after]
        )
    } else {
        value.to_owned()
    }
}

/// A name as a word of a netlist: nothing that ends a word or opens an
/// expression.
fn word(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_whitespace() || "(){}=,;'\"*$".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// A net's name as a circuit here has it, so that the netlist's reader
/// leaves it as it is.
fn net_name(flag: &str) -> String {
    let mut name: String = flag
        .to_lowercase()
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
    name
}

/// A symbol of the schematic, with what is said of it.
#[derive(Debug, Default)]
struct Instance {
    symbol: String,
    at: [i32; 2],
    turn: String,
    said: BTreeMap<String, String>,
}

/// Which points are joined.
struct Joined {
    of: BTreeMap<[i32; 2], usize>,
    up: Vec<usize>,
}

impl Joined {
    fn point(&mut self, at: [i32; 2]) -> usize {
        let next = self.up.len();
        let id = *self.of.entry(at).or_insert(next);
        if id == next {
            self.up.push(next);
        }
        id
    }

    fn top(&mut self, mut id: usize) -> usize {
        while self.up[id] != id {
            self.up[id] = self.up[self.up[id]];
            id = self.up[id];
        }
        id
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.top(a), self.top(b));
        if a != b {
            self.up[a.max(b)] = a.min(b);
        }
    }
}

/// Whether a point is on a wire between its ends.
fn on(point: [i32; 2], wire: [[i32; 2]; 2]) -> bool {
    let [a, b] = wire;
    let wide = |v: i32| i64::from(v);
    let cross = (wide(b[0]) - wide(a[0])) * (wide(point[1]) - wide(a[1]))
        - (wide(b[1]) - wide(a[1])) * (wide(point[0]) - wide(a[0]));
    cross == 0
        && point[0] >= a[0].min(b[0])
        && point[0] <= a[0].max(b[0])
        && point[1] >= a[1].min(b[1])
        && point[1] <= a[1].max(b[1])
}

/// A place of the schematic on our grid.
fn scaled(at: [i32; 2]) -> [f64; 2] {
    [f64::from(at[0]) / SCALE, f64::from(at[1]) / SCALE]
}

/// Reads a schematic. `given` holds the symbols that came with it; the
/// library is where a model that the file only names is looked for.
pub fn read(text: &str, given: &Symbols, library: &Library, asked: &Asked) -> Result<Read, String> {
    if text.len() > LONGEST {
        return Err(format!(
            "the file is {} bytes, and a schematic is read up to {LONGEST}",
            text.len()
        ));
    }
    if text.contains('\0') {
        return Err("this is not text: a schematic is".to_owned());
    }
    let mut lines = text.lines().map(str::trim_end);
    if !lines
        .next()
        .is_some_and(|first| first.trim_start().starts_with("Version"))
    {
        return Err(
            "this does not begin as an LTspice schematic does, with its `Version` line".to_owned(),
        );
    }
    let mut wires: Vec<[[i32; 2]; 2]> = Vec::new();
    let mut flags: Vec<([i32; 2], String)> = Vec::new();
    let mut instances: Vec<Instance> = Vec::new();
    // A directive's place and its lines.
    let mut directives: Vec<([i32; 2], Vec<String>)> = Vec::new();
    let mut left: Vec<String> = Vec::new();
    let mut sheets = 0;
    for (index, line) in lines.enumerate() {
        let number = index + 2;
        let said: Vec<&str> = line.split_whitespace().collect();
        let Some(head) = said.first().copied() else {
            continue;
        };
        let whole = |from: usize| -> Option<Vec<i32>> {
            said.get(from..)?
                .iter()
                .map(|word| word.parse::<i32>().ok())
                .collect()
        };
        let broken = || format!("line {number} is not whole: `{line}`");
        match head {
            "SHEET" => {
                sheets += 1;
                if sheets > 1 {
                    return Err(
                        "the file has more than one sheet, and one sheet is read".to_owned()
                    );
                }
            }
            "WIRE" => match whole(1).as_deref() {
                Some([x1, y1, x2, y2]) => wires.push([[*x1, *y1], [*x2, *y2]]),
                _ => return Err(broken()),
            },
            "FLAG" => {
                let at = said.get(1..3).and_then(|_| whole_two(&said[1..3]));
                match (at, said.get(3)) {
                    (Some(at), Some(name)) => flags.push((at, (*name).to_owned())),
                    _ => return Err(broken()),
                }
            }
            "SYMBOL" => {
                let at = said.get(2..4).and_then(whole_two);
                match (said.get(1), at, said.get(4)) {
                    (Some(symbol), Some(at), Some(turn)) => instances.push(Instance {
                        symbol: (*symbol).to_owned(),
                        at,
                        turn: (*turn).to_owned(),
                        said: BTreeMap::new(),
                    }),
                    _ => return Err(broken()),
                }
            }
            "SYMATTR" => {
                if let (Some(instance), Some(key)) = (instances.last_mut(), said.get(1)) {
                    let value = line
                        .trim_start()
                        .splitn(3, char::is_whitespace)
                        .nth(2)
                        .unwrap_or("")
                        .trim();
                    instance.said.insert((*key).to_owned(), value.to_owned());
                }
            }
            "TEXT" => {
                // TEXT x y how size, and then the text itself.
                let mut rest = line.trim_start();
                for _ in 0..5 {
                    rest = rest
                        .split_once(char::is_whitespace)
                        .map_or("", |(_, rest)| rest.trim_start());
                }
                let at = said.get(1..3).and_then(whole_two).unwrap_or([0, 0]);
                if let Some(directive) = rest.strip_prefix('!') {
                    directives.push((
                        at,
                        directive
                            .split("\\n")
                            .map(|piece| piece.trim().to_owned())
                            .filter(|piece| !piece.is_empty())
                            .collect(),
                    ));
                }
            }
            "BUSTAP" => left.push(format!(
                "line {number}: a bus tap is not taken: a bus is drawn here as its nets"
            )),
            // What is only drawn, or is about how it is shown.
            _ => {}
        }
        if wires.len() > MOST || instances.len() > MOST || flags.len() > MOST {
            return Err(format!(
                "the schematic has more than {MOST} wires, symbols or flags, and is not read"
            ));
        }
    }

    // What every instance is, and where its pins are.
    struct Drawn {
        name: String,
        symbol: String,
        letter: char,
        at: [i32; 2],
        pins: Vec<[i32; 2]>,
        shape: Shape,
        said: BTreeMap<String, String>,
    }
    let mut drawn: Vec<Drawn> = Vec::new();
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut unknown: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (index, instance) in instances.into_iter().enumerate() {
        let called = instance
            .said
            .get("InstName")
            .filter(|name| !name.is_empty())
            .cloned();
        let Some(mut shape) = shape_of(&instance.symbol, given) else {
            unknown
                .entry(instance.symbol.clone())
                .or_default()
                .push(called.unwrap_or_else(|| {
                    format!("the one at {},{}", instance.at[0], instance.at[1])
                }));
            continue;
        };
        if let Some(prefix) = instance.said.get("Prefix").filter(|p| !p.is_empty()) {
            shape.prefix = prefix.clone();
        }
        let letter = shape
            .prefix
            .chars()
            .next()
            .unwrap_or('X')
            .to_ascii_uppercase();
        let mut pins = Vec::new();
        for pin in &shape.pins {
            let Some([x, y]) = turned(*pin, &instance.turn) else {
                return Err(format!(
                    "the symbol at {},{} is turned `{}`, which is no way a symbol is turned",
                    instance.at[0], instance.at[1], instance.turn
                ));
            };
            pins.push([instance.at[0] + x, instance.at[1] + y]);
        }
        let called = word(&called.unwrap_or_else(|| format!("{letter}{}", index + 1)));
        // As LTspice does: a name that does not begin with the letter of
        // its kind is given it.
        let mut name = if called
            .chars()
            .next()
            .is_some_and(|c| c.to_ascii_uppercase() == letter)
        {
            called
        } else {
            format!("{letter}{called}")
        };
        while !names.insert(name.to_lowercase()) {
            name.push('_');
        }
        drawn.push(Drawn {
            name,
            symbol: instance.symbol,
            letter,
            at: instance.at,
            pins,
            shape,
            said: instance.said,
        });
    }
    for (symbol, called) in &unknown {
        let file = symbol.rsplit(['\\', '/']).next().unwrap_or(symbol);
        left.push(format!(
            "{} {} drawn with the symbol {}, whose pins are not known here: give its symbol \
             file, {file}.asy; {} left out",
            listed(called),
            if called.len() == 1 { "is" } else { "are" },
            symbol.replace("\\\\", "\\"),
            if called.len() == 1 {
                "it is"
            } else {
                "they are"
            },
        ));
    }

    // Which points are one net: the ends of a wire, and whatever lies on
    // a wire.
    let mut joined = Joined {
        of: BTreeMap::new(),
        up: Vec::new(),
    };
    for wire in &wires {
        let (a, b) = (joined.point(wire[0]), joined.point(wire[1]));
        joined.join(a, b);
    }
    for (at, _) in &flags {
        joined.point(*at);
    }
    for part in &drawn {
        for pin in &part.pins {
            joined.point(*pin);
        }
    }
    let points: Vec<([i32; 2], usize)> = joined.of.iter().map(|(at, id)| (*at, *id)).collect();
    for (at, id) in &points {
        for wire in &wires {
            if on(*at, *wire) {
                let end = joined.point(wire[0]);
                joined.join(*id, end);
            }
        }
    }
    // The names: a flag's, or a number for a net that has none.
    let mut called: BTreeMap<usize, String> = BTreeMap::new();
    let mut notes: Vec<String> = Vec::new();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut of_flag: BTreeMap<String, String> = BTreeMap::new();
    for (at, flag) in &flags {
        let id = joined.point(*at);
        let top = joined.top(id);
        let ground = flag == "0" || flag.eq_ignore_ascii_case("gnd");
        let name = if ground {
            "0".to_owned()
        } else {
            match of_flag.get(&flag.to_lowercase()) {
                Some(name) => name.clone(),
                None => {
                    let base = net_name(flag);
                    let mut name = base.clone();
                    let mut count = 1;
                    while name == "gnd" || !taken.insert(name.clone()) {
                        count += 1;
                        name = format!("{base}_{count}");
                    }
                    of_flag.insert(flag.to_lowercase(), name.clone());
                    name
                }
            }
        };
        match called.get(&top) {
            Some(known) if *known == name => {}
            Some(known) => {
                // Two names on one net: the ground's wins, then the first.
                let (kept, other) = if name == "0" {
                    (name.clone(), known.clone())
                } else {
                    (known.clone(), name.clone())
                };
                notes.push(format!(
                    "the file joins {other} and {}: they are one net, called {}",
                    if kept == "0" { "the ground" } else { &kept },
                    if kept == "0" { "the ground" } else { &kept },
                ));
                called.insert(top, kept);
            }
            None => {
                called.insert(top, name);
            }
        }
    }
    let mut count = 0;
    let mut net_at = |joined: &mut Joined, at: [i32; 2]| -> String {
        let id = joined.point(at);
        let top = joined.top(id);
        called
            .entry(top)
            .or_insert_with(|| {
                loop {
                    count += 1;
                    let name = format!("n{count:03}");
                    if taken.insert(name.clone()) {
                        break name;
                    }
                }
            })
            .clone()
    };

    // The netlist, as LTspice would write it, and where each line of it
    // is in the schematic.
    let mut deck = vec![String::new()];
    let mut places = vec![String::new()];
    // Where each element's pins are, with the net each is on.
    let mut anchors: BTreeMap<String, Vec<([f64; 2], String)>> = BTreeMap::new();
    // Where a source holds a net against the ground.
    let mut held: BTreeMap<String, [i32; 2]> = BTreeMap::new();
    let mut plain_faults: Vec<String> = Vec::new();
    let mut defaults: Vec<String> = Vec::new();
    // The kinds the symbols say their models are of.
    let mut said_kinds: BTreeMap<String, (String, BTreeSet<&'static str>)> = BTreeMap::new();
    let mut says = |model: &str, part: &Drawn| {
        if let Some(kind) = kind_said(&part.symbol, &part.shape.prefix) {
            said_kinds
                .entry(model.to_lowercase())
                .or_insert_with(|| (model.to_owned(), BTreeSet::new()))
                .1
                .insert(kind);
        }
    };
    for part in &drawn {
        let nets: Vec<String> = part
            .pins
            .iter()
            .map(|pin| net_at(&mut joined, *pin))
            .collect();
        anchors.insert(
            part.name.to_lowercase(),
            part.pins
                .iter()
                .zip(&nets)
                .map(|(pin, net)| {
                    let net = if net == "0" { "gnd" } else { net.as_str() };
                    (scaled(*pin), net.to_owned())
                })
                .collect(),
        );
        let of = |key: &str, fallback: &str| -> String {
            part.said
                .get(key)
                .map_or(fallback, String::as_str)
                .trim()
                .to_owned()
        };
        let value = of("Value", &part.shape.value);
        let value2 = of("Value2", &part.shape.value2);
        let model = of("SpiceModel", &part.shape.model);
        let extra = [
            of("SpiceLine", &part.shape.line),
            of("SpiceLine2", &part.shape.line2),
        ]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        // A value that is only the symbol's own is no value.
        let unset = value.is_empty() || value == part.shape.value;
        let mut words: Vec<String> = vec![part.name.clone()];
        words.extend(nets.iter().cloned());
        match part.letter {
            'R' | 'C' | 'L' => {
                if !(unset && value.len() <= 1) {
                    words.push(pointed(&value));
                }
                let faults = [value2, extra]
                    .into_iter()
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                if !faults.is_empty() {
                    plain_faults.push(format!("{} ({faults})", part.name));
                }
            }
            'V' | 'I' => {
                if !(unset && value.len() <= 1) {
                    words.push(value.clone());
                }
                if !value2.is_empty() {
                    words.push(value2);
                }
                if !extra.is_empty() {
                    plain_faults.push(format!("{} ({extra})", part.name));
                }
                if part.letter == 'V' && nets.len() == 2 {
                    if nets[1] == "0" && nets[0] != "0" {
                        held.entry(nets[0].clone()).or_insert(part.pins[0]);
                    } else if nets[0] == "0" && nets[1] != "0" {
                        held.entry(nets[1].clone()).or_insert(part.pins[1]);
                    }
                }
            }
            'D' | 'Q' | 'J' | 'M' | 'Z' => {
                // A transistor drawn with three pins has its body on its
                // source.
                if part.letter == 'M' && nets.len() == 3 {
                    words.push(nets[2].clone());
                }
                if unset {
                    defaults.push(part.name.clone());
                }
                says(&word(&value), part);
                words.push(word(&value));
            }
            'X' => {
                // The subcircuit is the value; a symbol that names a file
                // of models has the name in its second value.
                let library_file = [".lib", ".sub", ".mod", ".txt"]
                    .iter()
                    .any(|ending| model.to_lowercase().ends_with(ending));
                let mut settings: Vec<String> = Vec::new();
                let name = if !value.is_empty() {
                    settings.push(value2);
                    value.clone()
                } else if !model.is_empty() && !library_file {
                    settings.push(value2);
                    model
                } else {
                    let mut said = value2.split_whitespace();
                    let name = said.next().unwrap_or("").to_owned();
                    settings.push(said.collect::<Vec<_>>().join(" "));
                    name
                };
                if !name.is_empty() {
                    says(&word(&name), part);
                }
                words.push(word(&name));
                settings.push(extra);
                words.extend(
                    settings
                        .iter()
                        .flat_map(|text| text.split_whitespace())
                        .filter(|setting| setting.contains('='))
                        .map(str::to_owned),
                );
            }
            _ => {
                words.extend(
                    [value, value2, extra]
                        .into_iter()
                        .filter(|text| !text.is_empty()),
                );
            }
        }
        deck.push(words.join(" "));
        places.push(format!("at {},{}", part.at[0], part.at[1]));
    }
    for (at, lines) in &directives {
        for line in lines {
            deck.push(line.clone());
            places.push(format!("the text at {},{}", at[0], at[1]));
        }
    }
    deck.push(".end".to_owned());
    let mut text = deck.join("\n");
    text.push('\n');

    // What a symbol says of a model's kind stands where nobody said
    // otherwise, and where the symbols agree.
    let mut asked = asked.clone();
    for (model, kinds) in said_kinds.into_values() {
        let told = asked
            .kinds
            .keys()
            .any(|known| known.eq_ignore_ascii_case(&model));
        if let (false, Some(kind), 1) = (told, kinds.first(), kinds.len()) {
            asked.kinds.insert(model, (*kind).to_owned());
        }
    }
    if drawn.is_empty() {
        return Err(format!(
            "nothing in this schematic can be taken: it has no symbol whose pins are known \
             here{}",
            if left.is_empty() {
                String::new()
            } else {
                format!(" ({})", left.join("; "))
            }
        ));
    }
    let mut drafted = spice::drafted(&text, library, &asked, &places)?;
    drafted.left.splice(0..0, left);
    if !plain_faults.is_empty() {
        notes.push(format!(
            "what LTspice lets be said of a part beside its value is not taken, a series \
             resistance among it: {}",
            plain_faults.join(", ")
        ));
    }
    if !defaults.is_empty() {
        notes.push(format!(
            "{} {} no model chosen in the file, where LTspice takes a device of its own: \
             choose one",
            listed(&defaults),
            if defaults.len() == 1 { "has" } else { "have" },
        ));
    }
    drafted.notes.splice(0..0, notes);

    // Each part goes where the file has what it was made of, turned so
    // that its pins look the way the file's do.
    let draft = &mut drafted.draft;
    draft.description = draft.description.replace(
        "Read from a SPICE netlist.",
        "Read from an LTspice schematic.",
    );
    for part in &mut draft.parts {
        let mine: Vec<&([f64; 2], String)> = part
            .from
            .iter()
            .filter_map(|name| anchors.get(&name.to_lowercase()))
            .flatten()
            .collect();
        if mine.is_empty() {
            continue;
        }
        let middle = |points: &[[f64; 2]]| -> [f64; 2] {
            let n = points.len().max(1) as f64;
            [
                points.iter().map(|p| p[0]).sum::<f64>() / n,
                points.iter().map(|p| p[1]).sum::<f64>() / n,
            ]
        };
        let everything: Vec<[f64; 2]> = mine.iter().map(|anchor| anchor.0).collect();
        let Some(symbol) = symbol_for(&part.kind) else {
            let [x, y] = middle(&everything);
            part.place = Some(([x.round() as i32, y.round() as i32], 0, false));
            continue;
        };
        // Each pin of ours with where the file has its net at this part.
        let mut pairs: Vec<([f64; 2], [f64; 2])> = Vec::new();
        for pin in &symbol.pins {
            let Some(Some(net)) = part.pins.get(pin.name) else {
                continue;
            };
            let there: Vec<[f64; 2]> = mine
                .iter()
                .filter(|anchor| anchor.1 == *net)
                .map(|anchor| anchor.0)
                .collect();
            if !there.is_empty() {
                pairs.push(([f64::from(pin.x), f64::from(pin.y)], middle(&there)));
            }
        }
        if pairs.is_empty() {
            let [x, y] = middle(&everything);
            part.place = Some(([x.round() as i32, y.round() as i32], 0, false));
            continue;
        }
        let theirs: Vec<[f64; 2]> = pairs.iter().map(|pair| pair.1).collect();
        let centre = middle(&theirs);
        let mut best: Option<(f64, [i32; 2], u16, bool)> = None;
        for mirror in [false, true] {
            for rot in crate::symbol::ROTATIONS {
                let ours: Vec<[f64; 2]> = pairs
                    .iter()
                    .map(|pair| {
                        let [x, y] = pair.0;
                        rotated(if mirror { [-x, y] } else { [x, y] }, rot)
                    })
                    .collect();
                let own = middle(&ours);
                let alike: f64 = ours
                    .iter()
                    .zip(&theirs)
                    .map(|(a, b)| {
                        (a[0] - own[0]) * (b[0] - centre[0]) + (a[1] - own[1]) * (b[1] - centre[1])
                    })
                    .sum();
                if best.is_none_or(|known| alike > known.0 + 1e-9) {
                    let at = [
                        (centre[0] - own[0]).round() as i32,
                        (centre[1] - own[1]).round() as i32,
                    ];
                    best = Some((alike, at, rot, mirror));
                }
            }
        }
        part.place = best.map(|(_, at, rot, mirror)| (at, rot, mirror));
    }
    let whole = |at: [f64; 2]| [at[0].round() as i32, at[1].round() as i32];
    // A supply goes where its source was. The input and the output go
    // beside the drawing, the one to its left and the other to its
    // right, as high as the file has their nets.
    let mut spots: Vec<[i32; 2]> = draft
        .parts
        .iter()
        .filter_map(|part| part.place.map(|place| place.0))
        .collect();
    spots.extend(held.values().map(|at| whole(scaled(*at))));
    let left = spots.iter().map(|at| at[0]).min().unwrap_or(0) - BESIDE;
    let right = spots.iter().map(|at| at[0]).max().unwrap_or(0) + BESIDE;
    let top = spots.iter().map(|at| at[1]).min().unwrap_or(0) - BESIDE;
    let height = |net: &String| -> i32 {
        held.get(net.as_str())
            .map(|at| scaled(*at))
            .or_else(|| {
                anchors
                    .values()
                    .flatten()
                    .find(|anchor| anchor.1 == *net)
                    .map(|anchor| anchor.0)
            })
            .map_or(top, |at| whole(at)[1])
    };
    for (nth, (_, net, _)) in draft.supplies.iter().enumerate() {
        let at = held
            .get(net.as_str())
            .map_or([left + BESIDE + 12 * nth as i32, top - BESIDE], |at| {
                whole(scaled(*at))
            });
        draft.ports.insert(net.clone(), at);
    }
    if let Some(net) = &draft.input {
        draft.ports.insert(net.clone(), [left, height(net)]);
    }
    if let Some(net) = &draft.output {
        draft.ports.insert(net.clone(), [right, height(net)]);
    }
    Ok(drafted.read())
}

fn whole_two(words: &[&str]) -> Option<[i32; 2]> {
    match words {
        [x, y] => Some([x.parse().ok()?, y.parse().ok()?]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symbol_is_turned_the_way_ltspice_turns_it() {
        // The resistor's pins are at 16,16 and 16,96. Turned R90 at
        // 128,144 they are where LTspice's own example ends its wires:
        // 112,160 and 32,160.
        let at = |pin, turn| {
            let [x, y] = turned(pin, turn).unwrap();
            [128 + x, 144 + y]
        };
        assert_eq!(at([16, 16], "R90"), [112, 160]);
        assert_eq!(at([16, 96], "R90"), [32, 160]);
        assert_eq!(turned([64, 96], "R0"), Some([64, 96]));
        assert_eq!(turned([64, 96], "R180"), Some([-64, -96]));
        assert_eq!(turned([64, 96], "R270"), Some([96, -64]));
        assert_eq!(turned([64, 96], "M0"), Some([-64, 96]));
        assert_eq!(turned([64, 96], "M180"), Some([64, -96]));
        assert_eq!(turned([64, 96], "M90"), Some([-96, -64]));
        assert_eq!(turned([64, 96], "R45"), None);
        assert_eq!(turned([64, 96], "X0"), None);
        assert_eq!(turned([64, 96], ""), None);
    }

    #[test]
    fn a_value_with_its_prefix_for_a_point_is_read() {
        for (written, read) in [
            ("4k7", "4.7k"),
            ("2M2", "2.2M"),
            ("4R7", "4.7"),
            ("1n5", "1.5n"),
            ("10k", "10k"),
            ("1Meg", "1Meg"),
            ("{R1}", "{R1}"),
            ("k7", "k7"),
            ("4k7x", "4k7x"),
            ("", ""),
        ] {
            assert_eq!(pointed(written), read);
        }
    }

    #[test]
    fn a_file_is_text_however_ltspice_wrote_it() {
        let said = "Version 4\nSYMATTR Value 10µ\n";
        let wide: Vec<u8> = said.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut marked = vec![0xff, 0xfe];
        marked.extend(&wide);
        let latin: Vec<u8> = said.chars().map(|c| c as u8).collect();
        for bytes in [said.as_bytes(), &wide, &marked, &latin] {
            assert_eq!(text_of(bytes), "Version 4\nSYMATTR Value 10u\n");
        }
    }

    #[test]
    fn a_point_on_a_wire_is_on_it_and_one_beside_it_is_not() {
        let wire = [[0, 0], [64, 0]];
        assert!(on([32, 0], wire));
        assert!(on([0, 0], wire));
        assert!(on([64, 0], wire));
        assert!(!on([80, 0], wire));
        assert!(!on([32, 16], wire));
        let slanted = [[0, 0], [32, 32]];
        assert!(on([16, 16], slanted));
        assert!(!on([16, 0], slanted));
    }

    #[test]
    fn a_symbol_file_gives_its_pins_in_the_netlists_order() {
        let mut symbols = Symbols::default();
        symbols
            .add(
                "TL072",
                "Version 4\nSymbolType CELL\nLINE Normal 0 0 1 1\nSYMATTR Prefix X\n\
                 SYMATTR Value TL072\nPIN 32 64 NONE 0\nPINATTR PinName OUT\n\
                 PINATTR SpiceOrder 5\nPIN -32 80 NONE 0\nPINATTR PinName In+\n\
                 PINATTR SpiceOrder 1\nPIN -32 48 NONE 0\nPINATTR SpiceOrder 2\n\
                 PIN 0 32 NONE 0\nPINATTR SpiceOrder 3\nPIN 0 96 NONE 0\n\
                 PINATTR SpiceOrder 4\nPIN 0 0 NONE 0\nPINATTR PinName drawn only\n",
            )
            .unwrap();
        let shape = shape_of("Opamps\\\\TL072", &symbols).unwrap();
        assert_eq!(shape.prefix, "X");
        assert_eq!(shape.value, "TL072");
        assert_eq!(
            shape.pins,
            [[-32, 80], [-32, 48], [0, 32], [0, 96], [32, 64]]
        );
        for (text, why) in [
            (
                "Version 4\nSymbolType BLOCK\nPIN 0 0 NONE 0\n",
                "the symbol amp stands for another sheet of a hierarchy, and one sheet is read",
            ),
            (
                "Version 4\nPIN 0 0 NONE 0\nPINATTR SpiceOrder 1\n",
                "the symbol amp has no Prefix: it does not say what kind of element it is",
            ),
            (
                "Version 4\nSYMATTR Prefix X\nPIN 0 0 NONE 0\n",
                "the symbol amp has no pin with a SpiceOrder: nothing says what it joins",
            ),
        ] {
            assert_eq!(Symbols::default().add("amp", text).unwrap_err(), why);
        }
        // LTspice's own are known by their names, however they are written.
        assert!(shape_of("RES", &Symbols::default()).is_some());
        assert!(shape_of("Misc\\\\triode", &Symbols::default()).is_some());
        assert!(shape_of("OPAMPS\\\\OPAMP2", &Symbols::default()).is_some());
        assert!(shape_of("Opamps\\\\LT1001", &Symbols::default()).is_none());
    }
}
