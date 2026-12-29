//! Reading a KiCad schematic (`.kicad_sch`). A schematic holds the
//! symbols it is drawn with, pins and all, so nothing of KiCad's
//! libraries is needed: an instance's pins are where its own file says.
//! Wires, junctions and labels make the nets; a power symbol names one
//! everywhere; a sheet is another file, read with this one and joined
//! through its pins.
//!
//! A symbol is a drawing and not a kind of component, so the kind is
//! worked out from what the symbol has: its pins' names, its reference,
//! what its library calls it. What that does not settle is listed and
//! left out, never guessed. The parts stay where the file has them, each
//! sheet a stage.

use std::collections::{BTreeMap, BTreeSet};

use super::spice::{INPUTS, OUTPUTS};
use super::{Asked, Draft, Part, Read, fitted, listed, net_name, ops_of, written};
use crate::circuit::{Unit, natural_order, parse_quantity, split_reference};
use crate::models::{Library, pins_of};
use crate::sexpr::{Piece, children, head, pieces};

/// The largest file read: a schematic carries its symbols with it.
pub const LONGEST: usize = 16_000_000;
/// How many millimetres one unit of our grid stands for. KiCad's small
/// resistor is 5.08 from pin to pin and ours 6 units: at 0.8 a part of
/// ours is never longer than theirs, so what did not touch there does
/// not touch here.
const SCALE: f64 = 0.8;
/// How deep sheets may be inside sheets.
const DEEPEST: usize = 6;
/// The most symbols a drawing is read with.
const MOST: usize = 5000;
/// How far apart two sheets are put, and how far beside the drawing its
/// ports.
const BETWEEN: f64 = 14.0;
const BESIDE: i32 = 8;

/// The files of the sheets a schematic has inside it, by the names it
/// calls them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sheets(BTreeMap<String, String>);

impl Sheets {
    pub fn add(&mut self, name: &str, text: String) {
        self.0.insert(name.to_owned(), text);
    }
}

/// A part's fields that say what to order.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Ordered {
    /// The component it was said of.
    pub reference: String,
    pub kind: String,
    pub manufacturer: String,
    /// The maker's number for it.
    pub number: String,
    /// The address of its datasheet, if the file gives one.
    pub datasheet: String,
}

/// The sheets a file names, so that whoever reads files can read them:
/// the name of each file, as the schematic writes it.
pub fn sheets_of(text: &str) -> Result<Vec<String>, String> {
    let top = pieces(text, LONGEST, "schematic")?;
    let list = top.list().unwrap_or_default();
    Ok(children(list, "sheet")
        .filter_map(|sheet| property(sheet, &["Sheetfile", "Sheet file"]))
        .collect())
}

fn word_at(list: &[Piece], at: usize) -> Option<&str> {
    list.get(at).and_then(Piece::word)
}

fn number_at(list: &[Piece], at: usize) -> Option<f64> {
    word_at(list, at)?
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
}

/// A property's value, by any of the names it goes by.
fn property(list: &[Piece], names: &[&str]) -> Option<String> {
    children(list, "property")
        .find(|one| {
            word_at(one, 1).is_some_and(|name| names.iter().any(|n| n.eq_ignore_ascii_case(name)))
        })
        .and_then(|one| word_at(one, 2))
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty() && value != "~")
}

/// A place of a sheet, in hundredths of a millimetre: what two things
/// that touch have the same of.
type Point = [i64; 2];

fn point(x: f64, y: f64) -> Point {
    [(x * 100.0).round() as i64, (y * 100.0).round() as i64]
}

fn at_of(list: &[Piece]) -> Option<(f64, f64, i64)> {
    let at = children(list, "at").next()?;
    Some((
        number_at(at, 1)?,
        number_at(at, 2)?,
        number_at(at, 3).map_or(0, |angle| angle.round() as i64),
    ))
}

/// A pin of a symbol as its library has it.
#[derive(Debug, Clone)]
struct LibPin {
    number: String,
    name: String,
    at: [f64; 2],
    /// The unit it belongs to; 0 for every unit.
    unit: u32,
}

#[derive(Debug, Clone, Default)]
struct LibSymbol {
    power: bool,
    pins: Vec<LibPin>,
    /// What the library says of it, in capitals: its name, its keywords,
    /// its description.
    about: String,
}

fn library_of(top: &[Piece]) -> BTreeMap<String, LibSymbol> {
    let mut found = BTreeMap::new();
    for symbols in children(top, "lib_symbols") {
        for symbol in children(symbols, "symbol") {
            let Some(name) = word_at(symbol, 1) else {
                continue;
            };
            let mut lib = LibSymbol {
                power: children(symbol, "power").next().is_some(),
                ..LibSymbol::default()
            };
            lib.about = format!(
                "{} {} {}",
                name,
                property(symbol, &["ki_keywords"]).unwrap_or_default(),
                property(symbol, &["Description", "ki_description"]).unwrap_or_default()
            )
            .to_uppercase();
            for unit in children(symbol, "symbol") {
                // `NAME_unit_style`: the second style is the other way
                // of drawing a gate, and is not ours.
                let mut tail = word_at(unit, 1).unwrap_or_default().rsplit('_');
                let style: u32 = tail.next().and_then(|n| n.parse().ok()).unwrap_or(1);
                let number: u32 = tail.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                if style > 1 {
                    continue;
                }
                for pin in children(unit, "pin") {
                    let Some((x, y, _)) = at_of(pin) else {
                        continue;
                    };
                    let said = |what: &str| {
                        children(pin, what)
                            .next()
                            .and_then(|one| word_at(one, 1))
                            .unwrap_or_default()
                            .to_owned()
                    };
                    lib.pins.push(LibPin {
                        number: said("number"),
                        name: said("name"),
                        at: [x, y],
                        unit: number,
                    });
                }
            }
            found.insert(name.to_owned(), lib);
        }
    }
    found
}

/// A pin of a symbol on a sheet.
#[derive(Debug, Clone)]
struct Pin {
    number: String,
    /// In capitals.
    name: String,
    unit: u32,
    /// On our grid, in the sheet's own place.
    at: [f64; 2],
    /// Which point of the whole drawing it is.
    id: usize,
}

/// A symbol on a sheet that is a part.
#[derive(Debug, Clone)]
struct Drawn {
    reference: String,
    value: String,
    /// What its library calls it, without the library's name, in
    /// capitals.
    item: String,
    about: String,
    sheet: usize,
    pins: Vec<Pin>,
    manufacturer: String,
    number: String,
    datasheet: String,
}

/// Everything read so far, over all sheets.
#[derive(Default)]
struct Whole {
    /// Which points are joined.
    up: Vec<usize>,
    drawn: Vec<Drawn>,
    /// The names nets are given, each with how much it counts: a power
    /// symbol or a global label first, then a label of the first sheet,
    /// then one of another sheet, then a sheet's pin.
    named: Vec<(usize, u8, String)>,
    /// The names that are one net wherever they are.
    everywhere: BTreeMap<String, usize>,
    /// The sheets, by name, in the order they are read.
    sheets: Vec<String>,
    files: Vec<String>,
    left: Vec<String>,
    notes: Vec<String>,
}

impl Whole {
    fn fresh(&mut self) -> usize {
        self.up.push(self.up.len());
        self.up.len() - 1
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

    /// The point of the whole drawing that a name is, everywhere.
    fn global(&mut self, name: &str) -> usize {
        if let Some(id) = self.everywhere.get(name) {
            return *id;
        }
        let id = self.fresh();
        self.everywhere.insert(name.to_owned(), id);
        self.named.push((id, 0, name.to_owned()));
        id
    }
}

fn on(at: Point, wire: [Point; 2]) -> bool {
    let [a, b] = wire;
    let cross = (b[0] - a[0]) * (at[1] - a[1]) - (b[1] - a[1]) * (at[0] - a[0]);
    cross == 0
        && at[0] >= a[0].min(b[0])
        && at[0] <= a[0].max(b[0])
        && at[1] >= a[1].min(b[1])
        && at[1] <= a[1].max(b[1])
}

/// Reads one sheet and the sheets inside it. Gives the points of the
/// labels that lead out of it, by their names.
fn sheet(
    whole: &mut Whole,
    text: &str,
    name: &str,
    files: &Sheets,
    inside: &[String],
) -> Result<BTreeMap<String, usize>, String> {
    let top = pieces(text, LONGEST, "schematic")
        .map_err(|error| format!("{name} is not a KiCad schematic: {error}"))?;
    let top = top.list().unwrap_or_default();
    if head(top) != "kicad_sch" {
        return Err(format!(
            "{name} does not begin as a KiCad schematic does, with `(kicad_sch`{}",
            if head(top) == "kicad_pcb" {
                ": it is a board"
            } else {
                ""
            }
        ));
    }
    let index = whole.sheets.len();
    whole.sheets.push(name.to_owned());
    let library = library_of(top);

    let mut ids: BTreeMap<Point, usize> = BTreeMap::new();
    let mut id_of =
        |whole: &mut Whole, at: Point| -> usize { *ids.entry(at).or_insert_with(|| whole.fresh()) };
    let mut wires: Vec<[Point; 2]> = Vec::new();
    for wire in children(top, "wire").chain(children(top, "bus")) {
        if head(wire) == "bus" {
            continue;
        }
        let ends: Vec<Point> = children(wire, "pts")
            .flat_map(|pts| children(pts, "xy"))
            .filter_map(|xy| Some(point(number_at(xy, 1)?, number_at(xy, 2)?)))
            .collect();
        for pair in ends.windows(2) {
            let (a, b) = (id_of(whole, pair[0]), id_of(whole, pair[1]));
            whole.join(a, b);
            wires.push([pair[0], pair[1]]);
        }
    }
    if children(top, "bus").next().is_some() {
        whole.left.push(format!(
            "{name} has buses, which are not taken: a bus is drawn here as its nets"
        ));
    }
    for junction in children(top, "junction") {
        if let Some((x, y, _)) = at_of(junction) {
            id_of(whole, point(x, y));
        }
    }
    // Labels: one of a sheet is one net in that sheet, a global one
    // everywhere, and one of a hierarchy leads to the sheet above.
    let mut local: BTreeMap<String, usize> = BTreeMap::new();
    let mut out: BTreeMap<String, usize> = BTreeMap::new();
    for (kind, rank) in [("label", 1), ("global_label", 0), ("hierarchical_label", 3)] {
        for label in children(top, kind) {
            let (Some(said), Some((x, y, _))) = (word_at(label, 1), at_of(label)) else {
                continue;
            };
            let here = id_of(whole, point(x, y));
            match kind {
                "global_label" => {
                    let all = whole.global(said);
                    whole.join(here, all);
                }
                "hierarchical_label" => {
                    let known = *out.entry(said.to_owned()).or_insert(here);
                    whole.join(here, known);
                    whole.named.push((here, 3, said.to_owned()));
                }
                _ => {
                    let known = *local.entry(said.to_owned()).or_insert(here);
                    whole.join(here, known);
                    let rank = if index == 0 { rank } else { 2 };
                    whole.named.push((here, rank, said.to_owned()));
                }
            }
        }
    }

    // The symbols.
    for symbol in children(top, "symbol") {
        let lib_id = children(symbol, "lib_name")
            .chain(children(symbol, "lib_id"))
            .next()
            .and_then(|one| word_at(one, 1))
            .unwrap_or_default();
        let Some((x, y, angle)) = at_of(symbol) else {
            continue;
        };
        let reference = property(symbol, &["Reference"]).unwrap_or_default();
        let Some(lib) = library.get(lib_id) else {
            whole.left.push(format!(
                "{} on {name} is drawn with {lib_id}, which the file does not hold: it is left \
                 out",
                if reference.is_empty() {
                    "a symbol"
                } else {
                    &reference
                }
            ));
            continue;
        };
        let unit: u32 = children(symbol, "unit")
            .next()
            .and_then(|one| number_at(one, 1))
            .map_or(1, |n| n as u32);
        let mirror = children(symbol, "mirror")
            .next()
            .and_then(|one| word_at(one, 1))
            .unwrap_or_default();
        let mut pins = Vec::new();
        for pin in lib
            .pins
            .iter()
            .filter(|pin| pin.unit == 0 || pin.unit == unit)
        {
            // A library draws upwards and a sheet downwards; then the
            // turn, against the clock, and the mirror.
            let [px, py] = pin.at;
            let (mut dx, mut dy) = match angle.rem_euclid(360) {
                90 => (-py, -px),
                180 => (-px, py),
                270 => (py, px),
                _ => (px, -py),
            };
            if mirror == "x" {
                dy = -dy;
            }
            if mirror == "y" {
                dx = -dx;
            }
            let here = id_of(whole, point(x + dx, y + dy));
            pins.push(Pin {
                number: pin.number.clone(),
                name: pin.name.to_uppercase(),
                unit,
                at: [(x + dx) / SCALE, (y + dy) / SCALE],
                id: here,
            });
        }
        let value = property(symbol, &["Value"]).unwrap_or_default();
        if lib.power || reference.starts_with('#') {
            // A power symbol names its net everywhere, by its value. A
            // flag that only tells KiCad's checker a net is driven says
            // nothing.
            if lib.power && !lib.about.contains("PWR_FLAG") && !value.is_empty() {
                for pin in &pins {
                    let all = whole.global(&value);
                    whole.join(pin.id, all);
                }
            }
            continue;
        }
        let item = lib_id.rsplit(':').next().unwrap_or(lib_id).to_uppercase();
        whole.drawn.push(Drawn {
            reference,
            value,
            item,
            about: lib.about.clone(),
            sheet: index,
            pins,
            manufacturer: property(
                symbol,
                &[
                    "Manufacturer",
                    "Mfr",
                    "Mfg",
                    "MANUFACTURER_NAME",
                    "Manufacturer_Name",
                ],
            )
            .unwrap_or_default(),
            number: property(
                symbol,
                &[
                    "MPN",
                    "Manufacturer_Part_Number",
                    "Manufacturer Part Number",
                    "Mfr. Part #",
                    "Mfr_PN",
                    "Part Number",
                    "PartNumber",
                ],
            )
            .unwrap_or_default(),
            datasheet: property(symbol, &["Datasheet"]).unwrap_or_default(),
        });
        if whole.drawn.len() > MOST {
            return Err(format!(
                "the schematic has more than {MOST} symbols, and is not read"
            ));
        }
    }

    // The sheets inside this one, each joined through its pins.
    for inner in children(top, "sheet") {
        let called = property(inner, &["Sheetname", "Sheet name"]).unwrap_or_default();
        let Some(file) = property(inner, &["Sheetfile", "Sheet file"]) else {
            continue;
        };
        let mut pins: Vec<(String, usize)> = Vec::new();
        for pin in children(inner, "pin") {
            if let (Some(said), Some((x, y, _))) = (word_at(pin, 1), at_of(pin)) {
                pins.push((said.to_owned(), id_of(whole, point(x, y))));
            }
        }
        let Some(inner_text) = files.0.get(&file) else {
            whole.left.push(format!(
                "the sheet {called} is the file {file}, which was not given: what is on it is \
                 left out"
            ));
            continue;
        };
        if inside.len() >= DEEPEST || inside.contains(&file) {
            return Err(format!(
                "the sheet {file} is inside itself, or sheets are more than {DEEPEST} deep"
            ));
        }
        if whole.files.contains(&file) {
            whole.left.push(format!(
                "the sheet {called} is the file {file} a second time: a sheet that is used \
                 twice is read once, and its second use is left out"
            ));
            continue;
        }
        whole.files.push(file.clone());
        let mut deeper = inside.to_vec();
        deeper.push(file.clone());
        let name = if called.is_empty() {
            file.clone()
        } else {
            called
        };
        let leads = sheet(whole, inner_text, &name, files, &deeper)?;
        for (said, here) in pins {
            match leads.get(&said) {
                Some(there) => whole.join(here, *there),
                None => whole.left.push(format!(
                    "the sheet {name} has a pin {said} and no label of that name inside: it \
                     joins nothing"
                )),
            }
        }
    }

    // What lies on a wire is joined to it.
    let points: Vec<(Point, usize)> = ids.iter().map(|(at, id)| (*at, *id)).collect();
    for (at, id) in points {
        for wire in &wires {
            if on(at, *wire) {
                let end = ids[&wire[0]];
                whole.join(id, end);
            }
        }
    }
    Ok(out)
}

/// A value as a circuit here writes it, of what somebody typed into a
/// field: `10K`, `100nF`, `4k7`, `2.2µF/25V`, `1Meg`.
fn valued(text: &str, unit: Unit) -> Option<String> {
    let first = text
        .split(|c: char| c.is_whitespace() || matches!(c, '/' | ',' | ';' | '('))
        .next()?;
    let mut value: String = first
        .chars()
        .map(|c| if matches!(c, 'µ' | 'μ') { 'u' } else { c })
        .filter(|c| !matches!(c, '\u{2126}' | '\u{03a9}'))
        .collect();
    for (from, to) in [("Meg", "M"), ("MEG", "M"), ("meg", "M"), ("K", "k")] {
        value = value.replace(from, to);
    }
    let ending = match unit {
        Unit::Farad => "F",
        Unit::Henry => "H",
        _ => "",
    };
    if !ending.is_empty() && value.len() > 1 && value.ends_with(ending) {
        value.truncate(value.len() - 1);
    }
    let amount = parse_quantity(&value, unit)?;
    (amount > 0.0).then(|| written(amount))
}

/// A potentiometer's value with its taper, as it is marked on the part:
/// `A250k` and `250kA` are logarithmic, `B10k` linear, `C1M` the reverse.
/// The words beside it are what the control is called: `Fuzz B1k`.
fn tapered(text: &str) -> Option<(String, String)> {
    let letter = |c: char| matches!(c, 'A' | 'B' | 'C');
    let read = |word: &str| -> Option<(String, Option<char>)> {
        let (bare, taper) = if word.len() > 1 && word.starts_with(letter) {
            (&word[1..], word.chars().next())
        } else if word.len() > 2
            && word.ends_with(letter)
            && word.starts_with(|c: char| c.is_ascii_digit())
        {
            (&word[..word.len() - 1], word.chars().last())
        } else {
            (word, None)
        };
        if !bare.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        Some((valued(bare, Unit::Ohm)?, taper))
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    let (at, (value, taper)) = words
        .iter()
        .enumerate()
        .find_map(|(at, word)| Some((at, read(word)?)))?;
    let tapers = ["log", "audio", "lin", "linear", "revlog", "reverse"];
    let has = |what: &[&str]| {
        words
            .iter()
            .any(|word| what.contains(&word.to_lowercase().as_str()))
    };
    let name: Vec<&str> = words
        .iter()
        .enumerate()
        .filter(|(nth, word)| *nth != at && !tapers.contains(&word.to_lowercase().as_str()))
        .map(|(_, word)| *word)
        .collect();
    let value = match taper {
        Some('A') => format!("{value} log"),
        Some('C') => format!("{value} revlog"),
        Some(_) => value,
        None if has(&["revlog", "reverse"]) => format!("{value} revlog"),
        None if has(&["log", "audio"]) => format!("{value} log"),
        None => value,
    };
    Some((value, name.join(" ")))
}

/// The voltage a rail's name says: `+9V`, `-15V`, `+3V3`, `12V`.
fn volts_of(name: &str) -> Option<f64> {
    let (sign, rest) = match name.as_bytes().first()? {
        b'+' => (1.0, &name[1..]),
        b'-' => (-1.0, &name[1..]),
        _ => (1.0, name),
    };
    let (whole, part) = rest.split_once(['V', 'v'])?;
    if whole.is_empty()
        || !whole.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        || !part.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let text = if part.is_empty() {
        whole.to_owned()
    } else {
        format!("{whole}.{part}")
    };
    text.parse::<f64>().ok().map(|volts| sign * volts)
}

/// Whether a symbol's name is that of a kind of part and not of a part:
/// `Q_NPN_BCE`, `D`, `LED`, against `BC108`.
fn generic(item: &str) -> bool {
    ["Q_", "D_", "LED", "OPAMP", "DIODE"]
        .iter()
        .any(|start| item.starts_with(start))
        || matches!(item, "D" | "Q" | "NPN" | "PNP" | "TRIODE" | "PENTODE")
}

/// The names a ground goes by, the first that is there being the one.
const GROUNDS: [&str; 6] = ["GND", "0", "GNDREF", "GNDA", "GNDD", "Earth"];

/// What a symbol is a symbol of, with which of its pins is which of
/// ours. `Err` says why nothing settles it.
struct Kind {
    kind: &'static str,
    /// Our pin and the name or the number theirs goes by, for each part
    /// the symbol makes: one for each of its units that is a section.
    sections: Vec<Vec<(&'static str, usize)>>,
}

fn kind_of(drawn: &[&Drawn], asked: &Asked) -> Result<Kind, String> {
    let first = drawn[0];
    let pins: Vec<&Pin> = drawn.iter().flat_map(|one| &one.pins).collect();
    let named = |name: &str| pins.iter().position(|pin| pin.name == name);
    let numbered = |number: &str| pins.iter().position(|pin| pin.number == number);
    let letters: String = first
        .reference
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect::<String>()
        .to_uppercase();
    let item = first.item.as_str();
    let about = first.about.as_str();
    let one = |kind: &'static str, pins: Vec<(&'static str, usize)>| {
        Ok(Kind {
            kind,
            sections: vec![pins],
        })
    };
    let said = asked
        .kinds
        .iter()
        .find(|(model, _)| model.eq_ignore_ascii_case(&first.value))
        .map(|(_, kind)| kind.as_str());

    if pins.len() == 3
        && (item.starts_with("R_POT") || item.starts_with("POT") || letters == "RV")
        && let (Some(a), Some(wiper), Some(b)) = (numbered("1"), numbered("2"), numbered("3"))
    {
        let kind = if item.contains("TRIM") {
            "trimmer"
        } else {
            "potentiometer"
        };
        return one(kind, vec![("1", a), ("2", wiper), ("3", b)]);
    }
    if pins.len() == 2 {
        if let (Some(a), Some(k)) = (named("A"), named("K")) {
            let kind = if item.contains("ZENER") || item.starts_with("D_Z") {
                "zener"
            } else if item.contains("LED") {
                "led"
            } else {
                "diode"
            };
            return one(kind, vec![("a", a), ("k", k)]);
        }
        if let (Some(a), Some(b)) = (numbered("1"), numbered("2")) {
            if item.starts_with("C_POLARIZED")
                || item.starts_with("CP")
                || item.starts_with("C_POL")
            {
                return one("capacitor_polarized", vec![("+", a), ("-", b)]);
            }
            if matches!(letters.as_str(), "SW" | "S") {
                return one("switch_spst", vec![("1", a), ("2", b)]);
            }
            match letters.as_str() {
                // A source of a simulation: its first pin is its positive
                // end.
                "V" => {
                    let plus = named("+").unwrap_or(a);
                    let minus = named("-").unwrap_or(b);
                    return one("voltage_source", vec![("+", plus), ("-", minus)]);
                }
                "R" => return one("resistor", vec![("1", a), ("2", b)]),
                "C" => return one("capacitor", vec![("1", a), ("2", b)]),
                "L" => return one("inductor", vec![("1", a), ("2", b)]),
                _ => {}
            }
        }
    }
    if let (Some(b), Some(c), Some(e)) = (named("B"), named("C"), named("E")) {
        let kind = match (said, about.contains("NPN"), about.contains("PNP")) {
            (Some("npn"), _, _) | (None, true, false) => "npn",
            (Some("pnp"), _, _) | (None, false, true) => "pnp",
            _ => {
                return Err(format!(
                    "is a transistor, and nothing says which way it conducts: say the kind \
                     ({}=npn)",
                    first.value
                ));
            }
        };
        return one(kind, vec![("c", c), ("b", b), ("e", e)]);
    }
    if let (Some(g), Some(d), Some(s)) = (named("G"), named("D"), named("S")) {
        let has = |words: &[&str]| words.iter().any(|word| about.contains(word));
        let n = has(&[
            "NJFET",
            "NMOS",
            "N-CHANNEL",
            "N-MOS",
            "N-JFET",
            "Q_NJ",
            "Q_NM",
        ]);
        let p = has(&[
            "PJFET",
            "PMOS",
            "P-CHANNEL",
            "P-MOS",
            "P-JFET",
            "Q_PJ",
            "Q_PM",
        ]);
        let junction = has(&["JFET"]);
        let kind = match (said, junction, n, p) {
            (Some("jfet_n"), ..) | (None, true, true, false) => "jfet_n",
            (Some("jfet_p"), ..) | (None, true, false, true) => "jfet_p",
            (Some("mosfet_n"), ..) | (None, false, true, false) => "mosfet_n",
            (Some("mosfet_p"), ..) | (None, false, false, true) => "mosfet_p",
            _ => {
                return Err(format!(
                    "is a field-effect transistor, and nothing says of which kind: say it \
                     ({}=jfet_n)",
                    first.value
                ));
            }
        };
        return one(kind, vec![("d", d), ("g", g), ("s", s)]);
    }
    // An operational amplifier: each unit with a `+` and a `-` is a
    // section, the pin beside them its output; the supply pins are on
    // one unit, for all.
    let supply = |names: &[&str]| names.iter().find_map(|name| named(name));
    let units: BTreeSet<u32> = pins.iter().map(|pin| pin.unit).collect();
    let mut sections = Vec::new();
    for unit in &units {
        let of = |name: &str| {
            pins.iter()
                .position(|pin| pin.unit == *unit && pin.name == name)
        };
        if let (Some(plus), Some(minus)) = (of("+"), of("-")) {
            let rest: Vec<usize> = pins
                .iter()
                .enumerate()
                .filter(|(at, pin)| {
                    pin.unit == *unit && *at != plus && *at != minus && !pin.name.starts_with('V')
                })
                .map(|(at, _)| at)
                .collect();
            if let [out] = rest[..] {
                let mut section = vec![("+", plus), ("-", minus), ("out", out)];
                if let Some(at) = supply(&["V+", "VCC", "VCC+", "VDD", "VS+"]) {
                    section.push(("v+", at));
                }
                if let Some(at) = supply(&["V-", "VEE", "VCC-", "VSS", "VS-", "GND"]) {
                    section.push(("v-", at));
                }
                sections.push(section);
            }
        }
    }
    if !sections.is_empty() {
        return Ok(Kind {
            kind: "opamp",
            sections,
        });
    }
    // A valve: each unit with an anode, a grid and a cathode is a
    // triode; one with two grids a pentode.
    let mut triodes = Vec::new();
    for unit in &units {
        let of = |names: &[&str]| {
            pins.iter()
                .position(|pin| pin.unit == *unit && names.contains(&pin.name.as_str()))
        };
        if let (Some(a), Some(g1), Some(g2), Some(k)) =
            (of(&["A", "P"]), of(&["G1"]), of(&["G2"]), of(&["K"]))
        {
            let mut section = vec![("p", a), ("g2", g2), ("g1", g1), ("k", k)];
            if let Some(g3) = of(&["G3"]) {
                section.push(("g3", g3));
            }
            return one("pentode", section);
        }
        if let (Some(a), Some(g), Some(k)) = (of(&["A", "P"]), of(&["G"]), of(&["K"])) {
            triodes.push(vec![("p", a), ("g", g), ("k", k)]);
        }
    }
    if !triodes.is_empty() {
        return Ok(Kind {
            kind: "triode",
            sections: triodes,
        });
    }
    Err("is not a kind of part that is known here".to_owned())
}

/// Reads a schematic, with the files of the sheets inside it. `name` is
/// what the file is called, for what is said of it.
pub fn read(
    text: &str,
    name: &str,
    files: &Sheets,
    library: &Library,
    asked: &Asked,
) -> Result<(Read, Vec<Ordered>), String> {
    for (model, kind) in &asked.kinds {
        if pins_of(kind).is_none() {
            return Err(format!(
                "`{kind}` is not a kind of component that has a model, so {model} cannot be a \
                 model of one"
            ));
        }
    }
    let mut whole = Whole::default();
    sheet(&mut whole, text, name, files, &[])?;

    // The nets' names: the one that counts most, and a number for a net
    // that has none.
    let named = std::mem::take(&mut whole.named);
    let mut best: BTreeMap<usize, (u8, String)> = BTreeMap::new();
    let mut also: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for (id, rank, said) in named {
        let top = whole.top(id);
        also.entry(top).or_default().insert(said.clone());
        let better = best
            .get(&top)
            .is_none_or(|known| (rank, &said) < (known.0, &known.1));
        if better {
            best.insert(top, (rank, said));
        }
    }
    // The ground: the net somebody says it is, or the first of the names
    // a ground goes by that a net has.
    let ground = match &asked.ground {
        Some(said) => Some(
            also.iter()
                .find(|(_, names)| names.iter().any(|name| name.eq_ignore_ascii_case(said)))
                .map(|(top, _)| *top)
                .ok_or_else(|| {
                    format!("the ground is said to be {said}, and no net is called that")
                })?,
        ),
        None => GROUNDS.iter().find_map(|ground| {
            also.iter()
                .find(|(_, names)| names.contains(*ground))
                .map(|(top, _)| *top)
        }),
    };
    let mut net_of: BTreeMap<usize, String> = BTreeMap::new();
    let mut taken: BTreeSet<String> = BTreeSet::from(["gnd".to_owned()]);
    if let Some(top) = ground {
        net_of.insert(top, "gnd".to_owned());
    }
    // Our name for each name of the file, for what somebody asks by it.
    let mut ours: BTreeMap<String, String> = BTreeMap::new();
    let mut supplies: Vec<(String, String, f64)> = Vec::new();
    // The power symbols whose names say no voltage, and their nets.
    let mut unsaid: Vec<String> = Vec::new();
    let mut rails: Vec<String> = Vec::new();
    // The names that count most are given first, so that it is the
    // other of two nets of one name that gets a number.
    let mut ranked: Vec<(&usize, &(u8, String))> = best.iter().collect();
    ranked.sort_by(|a, b| (a.1, a.0).cmp(&(b.1, b.0)));
    for (top, (rank, said)) in ranked {
        let name = match net_of.get(top) {
            Some(name) => name.clone(),
            None => {
                let base = net_name(said);
                let mut name = base.clone();
                let mut count = 1;
                while !taken.insert(name.clone()) {
                    count += 1;
                    name = format!("{base}_{count}");
                }
                net_of.insert(*top, name.clone());
                name
            }
        };
        for other in &also[top] {
            ours.entry(other.to_lowercase())
                .or_insert_with(|| name.clone());
        }
        // A power symbol's net that is not the ground is a rail.
        if *rank == 0 && Some(*top) != ground && whole.everywhere.contains_key(said) {
            match volts_of(said) {
                Some(volts) => supplies.push((name.clone(), name.clone(), volts)),
                // Whatever it is called (`VCC`, `B+`, `HT`): the file
                // says it is a rail, and not what it is at.
                None => {
                    unsaid.push(said.clone());
                    rails.push(name.clone());
                }
            }
        }
    }
    let mut count = 0;
    let mut net = |whole: &mut Whole, id: usize| -> String {
        let top = whole.top(id);
        net_of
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

    // The parts: every symbol of one reference is one, or one for each
    // of its sections.
    let drawn = std::mem::take(&mut whole.drawn);
    let mut by_reference: BTreeMap<String, Vec<&Drawn>> = BTreeMap::new();
    let mut unnamed = 0;
    let numbered = |reference: &str| {
        !reference.is_empty()
            && !reference.ends_with('?')
            && reference.starts_with(|c: char| c.is_ascii_alphabetic())
    };
    let mut used: BTreeSet<String> = drawn
        .iter()
        .filter(|one| numbered(&one.reference))
        .map(|one| one.reference.clone())
        .collect();
    for one in &drawn {
        let reference = if numbered(&one.reference) {
            one.reference.clone()
        } else {
            // The next free number of its letter, so that it is a part.
            unnamed += 1;
            let letters: String = one
                .reference
                .chars()
                .take_while(char::is_ascii_alphabetic)
                .collect::<String>()
                .to_uppercase();
            let letters = if letters.is_empty() {
                "X".to_owned()
            } else {
                letters
            };
            let free = (1..)
                .map(|number| format!("{letters}{number}"))
                .find(|name| !used.contains(name))
                .unwrap_or_default();
            used.insert(free.clone());
            free
        };
        by_reference.entry(reference).or_default().push(one);
    }
    if unnamed > 0 {
        whole.left.push(format!(
            "{unnamed} {} no number in the file (`R?`): each is given the next free one; annotate \
             the schematic to have them as it would number them",
            if unnamed == 1 {
                "symbol has"
            } else {
                "symbols have"
            }
        ));
    }
    let mut references: Vec<&String> = by_reference.keys().collect();
    references.sort_by(|a, b| natural_order(a, b));
    let mut parts: Vec<Part> = Vec::new();
    let mut sheets_of_parts: Vec<usize> = Vec::new();
    let mut anchors: Vec<Vec<([f64; 2], String)>> = Vec::new();
    let mut ordered: Vec<Ordered> = Vec::new();
    let mut needs: BTreeSet<String> = BTreeSet::new();
    let mut unchosen: Vec<String> = Vec::new();
    let mut unknown: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut driven: Option<String> = None;
    // What a control is called, where its value says.
    let mut called: BTreeMap<String, String> = BTreeMap::new();
    // A reference of the file that is none here (`Q1A`, `TR2_1`, `r3`)
    // is given one that is: its letters and its number where that is
    // free, else the next free number of its letters. The answer says
    // which.
    let mut devices: BTreeSet<String> = references
        .iter()
        .filter_map(|reference| split_reference(reference))
        .map(|(device, _)| device.to_owned())
        .collect();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut here: BTreeMap<String, String> = BTreeMap::new();
    for reference in &references {
        if split_reference(reference).is_some() {
            continue;
        }
        let letters: String = reference
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .collect::<String>()
            .to_uppercase();
        let digits: String = reference[letters.len()..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        let kept = format!("{letters}{digits}");
        let name = if !digits.is_empty() && devices.insert(kept.clone()) {
            kept
        } else {
            (1..)
                .map(|number| format!("{letters}{number}"))
                .find(|name| devices.insert(name.clone()))
                .unwrap_or_default()
        };
        names.push(((*reference).clone(), name.clone()));
        here.insert((*reference).clone(), name);
    }
    for reference in references {
        let group = &by_reference[reference];
        let reference = here.get(reference).unwrap_or(reference);
        let first = group[0];
        let pins: Vec<&Pin> = group.iter().flat_map(|one| &one.pins).collect();
        let found = match kind_of(group, asked) {
            Ok(found) => found,
            Err(why) => {
                let nets: BTreeSet<String> =
                    pins.iter().map(|pin| net(&mut whole, pin.id)).collect();
                let nets: Vec<String> = nets.into_iter().collect();
                unknown
                    .entry(format!("{} ({why})", first.item))
                    .or_default()
                    .push(format!("{reference} on {}", listed(&nets)));
                continue;
            }
        };
        if found.kind == "voltage_source" {
            // A source of a simulation is what a port is here: a steady
            // one to the ground a supply, any other the input.
            let section = &found.sections[0];
            let plus = net(&mut whole, pins[section[0].1].id);
            let minus = net(&mut whole, pins[section[1].1].id);
            let steady = first
                .value
                .trim()
                .trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '=' || c == ' ')
                .trim_end_matches(['V', 'v'])
                .parse::<f64>()
                .ok()
                .filter(|volts| *volts != 0.0);
            let (held, sign) = if minus == "gnd" && plus != "gnd" {
                (plus, 1.0)
            } else if plus == "gnd" && minus != "gnd" {
                (minus, -1.0)
            } else {
                whole.left.push(format!(
                    "{reference} is a source between {plus} and {minus}, neither of them the \
                     ground alone: it is left out"
                ));
                continue;
            };
            match steady {
                Some(volts) => {
                    whole.notes.push(format!(
                        "{reference} holds {held} at {} V: that is a supply",
                        written(sign * volts)
                    ));
                    unsaid.retain(|name| ours.get(&name.to_lowercase()) != Some(&held));
                    rails.retain(|net| *net != held);
                    if !supplies.iter().any(|supply| supply.1 == held) {
                        supplies.push((held.clone(), held, sign * volts));
                    }
                }
                None if driven.is_none() => {
                    whole.notes.push(format!(
                        "{reference} drives {held}: that is the input, and its signal{} is not \
                         taken: the signal is said with an analysis",
                        if first.value.is_empty() || first.value.contains('$') {
                            String::new()
                        } else {
                            format!(" ({})", first.value)
                        }
                    ));
                    driven = Some(held);
                }
                None => whole.left.push(format!(
                    "{reference} is a second source of a signal, on {held}: it is left out"
                )),
            }
            continue;
        }
        let many = found.sections.len() > 1;
        for (nth, section) in found.sections.iter().enumerate() {
            let reference = if many {
                format!("{reference}{}", char::from(b'a' + nth as u8))
            } else {
                reference.clone()
            };
            let mut on: BTreeMap<String, Option<String>> = BTreeMap::new();
            let mut here = Vec::new();
            for (pin, at) in section {
                let name = net(&mut whole, pins[*at].id);
                on.insert((*pin).to_owned(), Some(name.clone()));
                // The supply pins of a part of several sections are drawn
                // once, apart from the sections: they do not say where a
                // section is.
                if !(many && pin.starts_with('v')) {
                    here.push((pins[*at].at, name));
                }
            }
            let (value, model) = match found.kind {
                "resistor" => (valued(&first.value, Unit::Ohm), None),
                "potentiometer" | "trimmer" => {
                    let read = tapered(&first.value);
                    if let Some((_, name)) = &read
                        && !name.is_empty()
                    {
                        called.insert(reference.clone(), name.clone());
                    }
                    (read.map(|read| read.0), None)
                }
                "switch_spst" => {
                    if !first.value.is_empty() && !first.value.eq_ignore_ascii_case(&first.item) {
                        called.insert(reference.clone(), first.value.clone());
                    }
                    (None, None)
                }
                "capacitor" | "capacitor_polarized" => (valued(&first.value, Unit::Farad), None),
                "inductor" => (valued(&first.value, Unit::Henry), None),
                _ => {
                    // The model is the value, where that is a model's
                    // name and not only the symbol's.
                    let known = library
                        .get(&first.value)
                        .or_else(|| library.get(&first.value.to_uppercase()));
                    match known {
                        Some(model) => (None, Some(model.name.clone())),
                        None if first.value.is_empty()
                            || (first.value.eq_ignore_ascii_case(&first.item)
                                && generic(&first.item)) =>
                        {
                            unchosen.push(reference.clone());
                            (None, None)
                        }
                        None => {
                            needs.insert(first.value.clone());
                            (None, Some(first.value.clone()))
                        }
                    }
                }
            };
            if value.is_none()
                && model.is_none()
                && pins_of(found.kind).is_none()
                && found.kind != "switch_spst"
            {
                whole.left.push(format!(
                    "{reference}'s value, `{}`, is not one that can be read: it is taken with \
                     none",
                    first.value
                ));
            }
            if nth == 0 && !first.number.is_empty() {
                ordered.push(Ordered {
                    reference: reference.clone(),
                    kind: found.kind.to_owned(),
                    manufacturer: first.manufacturer.clone(),
                    number: first.number.clone(),
                    datasheet: first.datasheet.clone(),
                });
            }
            parts.push(Part {
                reference,
                kind: found.kind.to_owned(),
                value,
                model,
                pins: on,
                ..Part::default()
            });
            sheets_of_parts.push(first.sheet);
            anchors.push(here);
        }
    }
    for (what, which) in &unknown {
        whole.left.push(format!(
            "{what}: {} left out",
            if which.len() == 1 {
                format!("{} is", which[0])
            } else {
                format!("{} are", which.join("; "))
            }
        ));
    }
    if parts.is_empty() {
        return Err(format!(
            "nothing in this schematic can be taken: it has no symbol of a kind of part that \
             is known here{}",
            if whole.left.is_empty() {
                String::new()
            } else {
                format!(" ({})", whole.left.join("; "))
            }
        ));
    }

    // Each sheet beside the one before, and each part where its sheet
    // has it.
    let mut shift = vec![0.0; whole.sheets.len()];
    let mut next = 0.0;
    for (index, by) in shift.iter_mut().enumerate() {
        let xs: Vec<f64> = anchors
            .iter()
            .zip(&sheets_of_parts)
            .filter(|(_, sheet)| **sheet == index)
            .flat_map(|(here, _)| here.iter().map(|anchor| anchor.0[0]))
            .collect();
        if xs.is_empty() {
            continue;
        }
        let (least, most) = xs
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, m), x| (l.min(*x), m.max(*x)));
        *by = (next - least).round();
        next += most - least + BETWEEN;
    }
    for ((part, here), sheet) in parts.iter_mut().zip(&mut anchors).zip(&sheets_of_parts) {
        for anchor in here.iter_mut() {
            anchor.0[0] += shift[*sheet];
        }
        let there: Vec<&([f64; 2], String)> = here.iter().collect();
        part.place = fitted(part, &there);
    }

    let mut notes = std::mem::take(&mut whole.notes);
    if let Some(top) = ground {
        let others: Vec<String> = also[&top]
            .iter()
            .filter(|name| !name.eq_ignore_ascii_case("gnd"))
            .cloned()
            .collect();
        if !others.is_empty() {
            notes.push(format!(
                "{} {} the ground here",
                listed(&others),
                if others.len() == 1 {
                    "is"
                } else {
                    "are joined to"
                }
            ));
        }
    } else {
        whole.left.push(format!(
            "no ground was found: no net is called {}; the circuit comes in with none, and \
             nothing can be simulated until one is said: say which net it is (ground=NAME) and \
             bring the file in again, or give a net the class ground",
            GROUNDS.join(", ").replacen(", Earth", " or Earth", 1)
        ));
    }
    let by_symbol: Vec<&(String, String, f64)> = supplies
        .iter()
        .filter(|supply| {
            !notes
                .iter()
                .any(|note| note.contains(&format!(" holds {} at ", supply.1)))
        })
        .collect();
    if !by_symbol.is_empty() {
        let said: Vec<String> = by_symbol
            .iter()
            .map(|supply| format!("{} ({} V)", supply.1, written(supply.2)))
            .collect();
        notes.push(format!(
            "{} {} taken as {} by {} in the file: a schematic has no source for it, and the \
             voltage is the one its name says",
            listed(&said),
            if said.len() == 1 { "is" } else { "are" },
            if said.len() == 1 {
                "a supply"
            } else {
                "supplies"
            },
            if said.len() == 1 {
                "its power symbol"
            } else {
                "their power symbols"
            },
        ));
    }
    if !unsaid.is_empty() {
        whole.left.push(format!(
            "{} {} a power symbol and no voltage in {}: it is a rail here; give {} a supply \
             port with the voltage it has, unless the circuit feeds it itself",
            listed(&unsaid),
            if unsaid.len() == 1 { "has" } else { "have" },
            if unsaid.len() == 1 {
                "its name"
            } else {
                "their names"
            },
            if unsaid.len() == 1 { "it" } else { "each" },
        ));
    }
    if !unchosen.is_empty() {
        notes.push(format!(
            "{} {} no model chosen in the file: its value is only its symbol's; choose one",
            listed(&unchosen),
            if unchosen.len() == 1 { "has" } else { "have" },
        ));
    }

    // The input and the output: said, or by their names.
    let used: BTreeSet<&String> = parts
        .iter()
        .flat_map(|part| part.pins.values().flatten())
        .collect();
    let asked_for = |what: &str, said: &Option<String>| -> Result<Option<String>, String> {
        let Some(said) = said else {
            return Ok(None);
        };
        ours.get(&said.to_lowercase())
            .or_else(|| {
                used.iter()
                    .find(|net| ***net == said.to_lowercase())
                    .copied()
            })
            .cloned()
            .map(Some)
            .ok_or_else(|| format!("the {what} is said to be {said}, and no net is called that"))
    };
    // By its name, and never a net a supply holds or the file calls a
    // rail.
    let by_name = |names: &[&str]| {
        names.iter().find_map(|name| {
            ours.get(*name)
                .filter(|net| {
                    used.contains(net)
                        && !supplies.iter().any(|supply| supply.1 == **net)
                        && !rails.contains(net)
                })
                .cloned()
        })
    };
    let mut input = asked_for("input", &asked.input)?.or(driven);
    let mut output = asked_for("output", &asked.output)?;
    if input.is_none() {
        input = by_name(&INPUTS);
        match &input {
            Some(net) => notes.push(format!("the input is taken to be {net}, by its name")),
            None => whole
                .left
                .push("no input was found: no net is called in; say which net it is".to_owned()),
        }
    }
    if output.is_none() {
        output = by_name(&OUTPUTS).filter(|net| Some(net) != input.as_ref());
        match &output {
            Some(net) => notes.push(format!("the output is taken to be {net}, by its name")),
            None => whole.left.push(
                "no output was found: no net is called spk or out; say which net it is".to_owned(),
            ),
        }
    }

    // The ports beside the drawing: supplies above, the input to its
    // left and the output to its right, as high as their nets.
    let spots: Vec<[i32; 2]> = parts
        .iter()
        .filter_map(|part| part.place.map(|p| p.0))
        .collect();
    let left = spots.iter().map(|at| at[0]).min().unwrap_or(0) - BESIDE;
    let right = spots.iter().map(|at| at[0]).max().unwrap_or(0) + BESIDE;
    let top = spots.iter().map(|at| at[1]).min().unwrap_or(0) - BESIDE;
    let height = |net: &String| {
        anchors
            .iter()
            .flatten()
            .find(|anchor| anchor.1 == *net)
            .map_or(top, |anchor| anchor.0[1].round() as i32)
    };
    let mut ports: BTreeMap<String, [i32; 2]> = BTreeMap::new();
    for (nth, supply) in supplies.iter().enumerate() {
        ports.insert(
            supply.1.clone(),
            [left + BESIDE + 12 * nth as i32, top - BESIDE],
        );
    }
    if let Some(net) = &input {
        ports.insert(net.clone(), [left, height(net)]);
    }
    if let Some(net) = &output {
        ports.insert(net.clone(), [right, height(net)]);
    }

    let sheets = if whole.sheets.len() > 1 {
        whole
            .sheets
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let on: Vec<usize> = sheets_of_parts
                    .iter()
                    .enumerate()
                    .filter(|(_, sheet)| **sheet == index)
                    .map(|(part, _)| part)
                    .collect();
                (name.clone(), on)
            })
            .filter(|(_, on)| !on.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    let title = asked
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| name.to_owned());
    // A potentiometer is a control, at its middle until somebody says.
    let controls: Vec<(String, String, f64)> = parts
        .iter()
        .filter(|part| {
            matches!(
                part.kind.as_str(),
                "potentiometer" | "trimmer" | "switch_spst"
            )
        })
        .map(|part| {
            let name = called.get(&part.reference).unwrap_or(&part.reference);
            (part.reference.clone(), name.clone(), 0.5)
        })
        .collect();
    if !controls.is_empty() {
        let which: Vec<String> = controls.iter().map(|control| control.0.clone()).collect();
        notes.push(format!(
            "{} {} a control, a potentiometer at its middle and a switch off, called by \
             what its value says beside the figure or else by its reference",
            listed(&which),
            if which.len() == 1 { "is" } else { "are each" },
        ));
    }
    let draft = Draft {
        name: title.clone(),
        description: "Read from a KiCad schematic.".to_owned(),
        parts,
        controls,
        supplies,
        rails,
        input,
        output,
        ground: "gnd".to_owned(),
        ports,
        sheets,
    };
    let ops = ops_of(&draft, &mut notes);
    Ok((
        Read {
            name: title,
            ops,
            models: Vec::new(),
            definitions: String::new(),
            needs: needs
                .into_iter()
                .map(|model| {
                    format!(
                        "{model} is named and is not in the library: find its model and bring \
                         it in"
                    )
                })
                .collect(),
            notes,
            left: whole.left,
            names,
        },
        ordered,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_read_however_it_was_typed() {
        for (typed, unit, read) in [
            ("10K", Unit::Ohm, Some("10k")),
            ("4k7", Unit::Ohm, Some("4.7k")),
            ("100R", Unit::Ohm, Some("100")),
            ("1Meg", Unit::Ohm, Some("1M")),
            ("470\u{2126}", Unit::Ohm, Some("470")),
            ("470\u{03a9}", Unit::Ohm, Some("470")),
            ("100nF", Unit::Farad, Some("100n")),
            ("2.2µF/25V", Unit::Farad, Some("2.2u")),
            ("10uF 16V", Unit::Farad, Some("10u")),
            ("47p", Unit::Farad, Some("47p")),
            ("10mH", Unit::Henry, Some("10m")),
            ("R", Unit::Ohm, None),
            ("DNP", Unit::Ohm, None),
            ("", Unit::Farad, None),
            ("0", Unit::Ohm, None),
        ] {
            assert_eq!(valued(typed, unit).as_deref(), read, "{typed}");
        }
    }

    #[test]
    fn a_potentiometers_marking_says_its_taper() {
        for (typed, value, name) in [
            ("A250k", "250k log", ""),
            ("250kA", "250k log", ""),
            ("B10K", "10k", ""),
            ("C1M", "1M revlog", ""),
            ("100k", "100k", ""),
            ("500k log", "500k log", ""),
            ("50k audio", "50k log", ""),
            ("Fuzz B1k", "1k", "Fuzz"),
            ("Volume A500k", "500k log", "Volume"),
            ("Q2 bias 20k", "20k", "Q2 bias"),
        ] {
            assert_eq!(
                tapered(typed),
                Some((value.to_owned(), name.to_owned())),
                "{typed}"
            );
        }
        assert_eq!(tapered("POT"), None);
        assert_eq!(tapered("Bass"), None);
    }

    #[test]
    fn a_rails_name_says_its_voltage_or_does_not() {
        for (name, volts) in [
            ("+9V", Some(9.0)),
            ("-15V", Some(-15.0)),
            ("+3V3", Some(3.3)),
            ("12V", Some(12.0)),
            ("+4.5V", Some(4.5)),
            ("VCC", None),
            ("+VDC", None),
            ("V+", None),
            ("VREF", None),
            ("", None),
        ] {
            assert_eq!(volts_of(name), volts, "{name}");
        }
    }
}
