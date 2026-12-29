//! Readers of what a board's export writes, which share nothing with
//! what wrote it, and what the files of one export must say of each
//! other. Shared by the tests of fabrication and of any circuit.

#![allow(dead_code)]

use std::collections::BTreeMap;

use daudio_core::board::Board;
use daudio_core::circuit::Circuit;
use daudio_core::parts::Part;

// ---- A Gerber reader of its own ------------------------------------

/// What a Gerber file draws, in millimetres, in the order drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawn {
    Flash {
        at: [f64; 2],
        across: f64,
    },
    Stroke {
        a: [f64; 2],
        b: [f64; 2],
        across: f64,
    },
    Region {
        corners: Vec<[f64; 2]>,
    },
}

#[derive(Debug, Default)]
pub struct Image {
    pub function: String,
    /// Each thing drawn, and whether it adds copper or takes it away.
    pub drawn: Vec<(Drawn, bool)>,
}

pub fn segment_away(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let long = dx * dx + dy * dy;
    let t = if long == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / long).clamp(0.0, 1.0)
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

pub fn in_polygon(p: [f64; 2], corners: &[[f64; 2]]) -> bool {
    let mut inside = false;
    for index in 0..corners.len() {
        let (a, b) = (corners[index], corners[(index + 1) % corners.len()]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
        {
            inside = !inside;
        }
    }
    inside
}

impl Drawn {
    pub fn holds(&self, p: [f64; 2]) -> bool {
        match self {
            Self::Flash { at, across } => (p[0] - at[0]).hypot(p[1] - at[1]) <= across / 2.0,
            Self::Stroke { a, b, across } => segment_away(p, *a, *b) <= across / 2.0,
            Self::Region { corners } => in_polygon(p, corners),
        }
    }
}

impl Image {
    /// Reads a file as the specification says it is read: the format of
    /// its numbers, its unit, its round tools, and then what is drawn
    /// with them, dark or clear.
    pub fn read(text: &str) -> Self {
        let mut image = Self::default();
        let mut tools: BTreeMap<u32, f64> = BTreeMap::new();
        let mut tool = None;
        let mut decimals = None;
        let mut metric = false;
        let mut dark = true;
        let mut at = [0.0, 0.0];
        let mut region: Option<Vec<[f64; 2]>> = None;
        let mut ended = false;
        for line in text.lines() {
            assert!(!ended, "something after the end of the file: {line}");
            if let Some(command) = line.strip_prefix('%') {
                let command = command.strip_suffix("*%").expect(line);
                if let Some(function) = command.strip_prefix("TF.FileFunction,") {
                    image.function = function.to_owned();
                } else if command.starts_with("TF.") {
                } else if let Some(format) = command.strip_prefix("FSLAX") {
                    let (x, y) = format.split_once('Y').unwrap();
                    assert_eq!(x, y);
                    decimals = Some(x[1..].parse::<i32>().unwrap());
                } else if command == "MOMM" {
                    metric = true;
                } else if command == "LPD" {
                    dark = true;
                } else if command == "LPC" {
                    dark = false;
                } else if let Some(definition) = command.strip_prefix("ADD") {
                    let (number, shape) = definition.split_once("C,").expect(line);
                    assert!(
                        tools
                            .insert(number.parse().unwrap(), shape.parse().unwrap())
                            .is_none()
                    );
                } else {
                    panic!("a command this reader does not know: {line}");
                }
                continue;
            }
            let word = line.strip_suffix('*').expect(line);
            match word {
                "G01" => {}
                "G36" => region = Some(Vec::new()),
                "G37" => {
                    let mut corners = region.take().expect("a region ended that never began");
                    assert_eq!(corners.first(), corners.last(), "a region not closed");
                    corners.pop();
                    assert!(corners.len() >= 3);
                    image.drawn.push((Drawn::Region { corners }, dark));
                }
                "M02" => ended = true,
                _ if word.starts_with('D') => {
                    let number: u32 = word[1..].parse().unwrap();
                    assert!(number >= 10 && tools.contains_key(&number), "{line}");
                    tool = Some(number);
                }
                _ => {
                    let decimals = decimals.expect("a coordinate before the format");
                    assert!(metric, "a coordinate before the unit");
                    let rest = word.strip_prefix('X').expect(line);
                    let (x, rest) = rest.split_once('Y').expect(line);
                    let (y, code) = rest.split_once('D').expect(line);
                    let scale = 10f64.powi(decimals);
                    let to = [
                        x.parse::<i64>().unwrap() as f64 / scale,
                        y.parse::<i64>().unwrap() as f64 / scale,
                    ];
                    match (code, region.as_mut()) {
                        ("02", Some(corners)) => {
                            assert!(corners.is_empty());
                            corners.push(to);
                        }
                        ("01", Some(corners)) => corners.push(to),
                        ("02", None) => {}
                        ("01", None) => image.drawn.push((
                            Drawn::Stroke {
                                a: at,
                                b: to,
                                across: tools[&tool.expect("drawn with no tool")],
                            },
                            dark,
                        )),
                        ("03", None) => image.drawn.push((
                            Drawn::Flash {
                                at: to,
                                across: tools[&tool.expect("flashed with no tool")],
                            },
                            dark,
                        )),
                        _ => panic!("{line}"),
                    }
                    at = to;
                }
            }
        }
        assert!(ended, "the file does not end");
        image
    }

    /// Whether there is copper at a point: what was drawn last there
    /// says.
    pub fn copper_at(&self, p: [f64; 2]) -> bool {
        self.drawn
            .iter()
            .rev()
            .find(|(drawn, _)| drawn.holds(p))
            .is_some_and(|(_, dark)| *dark)
    }
}

/// A drill file read: each hole's place and diameter, in millimetres.
pub fn drilled(text: &str) -> Vec<([f64; 2], f64)> {
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("M48"));
    let mut sizes: BTreeMap<u32, f64> = BTreeMap::new();
    let mut metric = false;
    for line in lines.by_ref() {
        if line == "%" {
            break;
        }
        if line == "METRIC" {
            metric = true;
        } else if let Some(tool) = line.strip_prefix('T') {
            let (number, size) = tool.split_once('C').unwrap();
            sizes.insert(number.parse().unwrap(), size.parse().unwrap());
        } else {
            assert!(line.starts_with(';') || line == "FMAT,2", "{line}");
        }
    }
    assert!(metric);
    let mut holes = Vec::new();
    let mut size = None;
    let mut ended = false;
    for line in lines {
        assert!(!ended);
        match line {
            "G90" | "G05" => {}
            "T0" => size = None,
            "M30" => ended = true,
            _ if line.starts_with('T') => size = Some(sizes[&line[1..].parse().unwrap()]),
            _ => {
                let (x, y) = line.strip_prefix('X').unwrap().split_once('Y').unwrap();
                holes.push((
                    [x.parse().unwrap(), y.parse().unwrap()],
                    size.expect("a hole with no tool"),
                ));
            }
        }
    }
    assert!(ended);
    holes
}

// ---- The KiCad file, as nested lists --------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Sexp {
    Word(String),
    List(Vec<Sexp>),
}

pub fn sexp(text: &str) -> Sexp {
    let mut stack: Vec<Vec<Sexp>> = vec![Vec::new()];
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '(' => stack.push(Vec::new()),
            ')' => {
                let done = stack.pop().unwrap();
                stack
                    .last_mut()
                    .expect("a list closed that never opened")
                    .push(Sexp::List(done));
            }
            '"' => {
                let mut word = String::new();
                for next in letters.by_ref() {
                    if next == '"' {
                        break;
                    }
                    assert_ne!(next, '\\');
                    word.push(next);
                }
                stack.last_mut().unwrap().push(Sexp::Word(word));
            }
            _ if letter.is_whitespace() => {}
            _ => {
                let mut word = String::from(letter);
                while let Some(next) = letters.peek() {
                    if next.is_whitespace() || *next == '(' || *next == ')' {
                        break;
                    }
                    word.push(letters.next().unwrap());
                }
                stack.last_mut().unwrap().push(Sexp::Word(word));
            }
        }
    }
    assert_eq!(stack.len(), 1, "a list left open");
    let mut top = stack.pop().unwrap();
    assert_eq!(top.len(), 1);
    top.pop().unwrap()
}

impl Sexp {
    pub fn list(&self) -> &[Sexp] {
        match self {
            Self::List(items) => items,
            Self::Word(word) => panic!("{word} is no list"),
        }
    }

    pub fn word(&self) -> &str {
        match self {
            Self::Word(word) => word,
            Self::List(_) => panic!("a list where a word was looked for"),
        }
    }

    pub fn named(&self) -> &str {
        self.list()[0].word()
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Sexp> {
        self.list()
            .iter()
            .filter(move |item| matches!(item, Self::List(items) if items.first() == Some(&Self::Word(name.to_owned()))))
    }

    pub fn one<'a>(&'a self, name: &'a str) -> &'a Sexp {
        self.all(name).next().unwrap_or_else(|| panic!("no {name}"))
    }

    /// A number of a list, as micrometres.
    pub fn um(&self, index: usize) -> i64 {
        (self.list()[index].word().parse::<f64>().unwrap() * 1000.0).round() as i64
    }
}

// ---- One export's files, held against each other --------------------

/// What an export's files were found to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Agreed {
    /// Pads with a hole, vias, and holes with no copper.
    pub pads: usize,
    pub vias: usize,
    pub bare: usize,
}

/// The least copper a file must show round a plated hole, and how far
/// beyond a hole's wall the mask is looked at: millimetres.
const RING: f64 = 0.1;

/// Reads everything an export writes of a board and holds the files to
/// each other, and to nothing of the board itself: every pad with a
/// hole and every via of the KiCad file has a hit in the drill file, of
/// its size and at its place, and every hit is one of them; each such
/// hole has copper round it on both copper layers; a pad's is open in
/// the mask on both sides and a via's on neither; a hole with no copper
/// is in the other drill file and has no copper at it; and no hole
/// breaks into another or leaves the board.
pub fn files_agree(name: &str, board: &Board, circuit: &Circuit, catalogue: &[Part]) -> Agreed {
    let files = board
        .fabrication(circuit, catalogue)
        .unwrap_or_else(|said| panic!("{name}: {said}"));
    let file = |ending: &str| {
        files
            .iter()
            .find(|file| file.ending == ending)
            .map(|file| file.text.as_str())
    };
    let image = |ending: &str| {
        Image::read(file(ending).unwrap_or_else(|| panic!("{name}: no file {ending}")))
    };
    let kicad = sexp(
        &board
            .kicad(circuit, catalogue)
            .unwrap_or_else(|said| panic!("{name}: {said}")),
    );
    // The outline, as the KiCad file has it: the other files count from
    // its lower left corner, upwards, in millimetres.
    let corners: Vec<[i64; 2]> = kicad
        .all("gr_line")
        .filter(|line| line.one("layer").list()[1].word() == "Edge.Cuts")
        .map(|line| [line.one("start").um(1), line.one("start").um(2)])
        .collect();
    assert!(corners.len() >= 3, "{name}: the outline");
    let left = corners.iter().map(|corner| corner[0]).min().unwrap();
    let right = corners.iter().map(|corner| corner[0]).max().unwrap();
    let top = corners.iter().map(|corner| corner[1]).min().unwrap();
    let bottom = corners.iter().map(|corner| corner[1]).max().unwrap();
    let key = |x: i64, y: i64, drill: i64| (x - left, bottom - y, drill);
    let mut pads = Vec::new();
    let mut bare = Vec::new();
    for footprint in kicad.all("footprint") {
        let at = footprint.one("at");
        assert_eq!(
            at.list().len(),
            3,
            "{name}: a footprint is written unturned"
        );
        for pad in footprint.all("pad") {
            let Some(drill) = pad.all("drill").next().map(|drill| drill.um(1)) else {
                continue;
            };
            let on = pad.one("at");
            let hole = key(at.um(1) + on.um(1), at.um(2) + on.um(2), drill);
            if pad.list()[2].word() == "np_thru_hole" {
                bare.push(hole);
            } else {
                pads.push(hole);
            }
        }
    }
    let vias: Vec<(i64, i64, i64)> = kicad
        .all("via")
        .map(|via| {
            key(
                via.one("at").um(1),
                via.one("at").um(2),
                via.one("drill").um(1),
            )
        })
        .collect();
    let um = |mm: f64| (mm * 1000.0).round() as i64;
    let hits = |ending: &str| -> Vec<(i64, i64, i64)> {
        let mut hits: Vec<_> = file(ending)
            .map(drilled)
            .unwrap_or_default()
            .into_iter()
            .map(|(at, drill)| (um(at[0]), um(at[1]), um(drill)))
            .collect();
        hits.sort_unstable();
        hits
    };
    // Each drill file is the KiCad file's holes of its kind, no more.
    let mut plated: Vec<_> = pads.iter().chain(&vias).copied().collect();
    plated.sort_unstable();
    assert_eq!(hits("-PTH.drl"), plated, "{name}: holes with copper");
    bare.sort_unstable();
    assert_eq!(hits("-NPTH.drl"), bare, "{name}: holes without copper");
    // A file of holes is written only where there are some.
    assert_eq!(file("-PTH.drl").is_some(), !plated.is_empty(), "{name}");
    assert_eq!(file("-NPTH.drl").is_some(), !bare.is_empty(), "{name}");

    let copper = [image("-F_Cu.gbr"), image("-B_Cu.gbr")];
    let masks = [image("-F_Mask.gbr"), image("-B_Mask.gbr")];
    let round = |at: (i64, i64, i64), out: f64| -> Vec<[f64; 2]> {
        let far = at.2 as f64 / 2000.0 + out;
        (0..12)
            .map(|step| {
                let turn = f64::from(step) * std::f64::consts::PI / 6.0;
                [
                    at.0 as f64 / 1000.0 + far * turn.cos(),
                    at.1 as f64 / 1000.0 + far * turn.sin(),
                ]
            })
            .collect()
    };
    for (holes, pad) in [(&pads, true), (&vias, false)] {
        for hole in holes {
            for layer in &copper {
                for p in round(*hole, RING) {
                    assert!(
                        layer.copper_at(p),
                        "{name}, {}: no copper {RING} mm from the hole at {hole:?}",
                        layer.function
                    );
                }
            }
            // A pad is open to be soldered, on both sides; a via is
            // covered.
            for mask in &masks {
                for p in round(*hole, RING) {
                    assert_eq!(
                        mask.copper_at(p),
                        pad,
                        "{name}, {}: the mask at the hole at {hole:?}",
                        mask.function
                    );
                }
            }
        }
    }
    for hole in &bare {
        for layer in &copper {
            for p in round(*hole, 0.0) {
                assert!(
                    !layer.copper_at(p),
                    "{name}, {}: copper at the bare hole at {hole:?}",
                    layer.function
                );
            }
        }
    }
    // No hole breaks into another, and none leaves the board.
    let all: Vec<_> = plated.iter().chain(&bare).copied().collect();
    for (index, a) in all.iter().enumerate() {
        assert!(
            a.0 - a.2 / 2 > 0
                && a.1 - a.2 / 2 > 0
                && a.0 + a.2 / 2 < right - left
                && a.1 + a.2 / 2 < bottom - top,
            "{name}: the hole at {a:?} is not on the board"
        );
        for b in &all[index + 1..] {
            let apart = ((a.0 - b.0) as f64).hypot((a.1 - b.1) as f64);
            assert!(
                apart > (a.2 + b.2) as f64 / 2.0,
                "{name}: the holes at {a:?} and {b:?} run into each other"
            );
        }
    }
    Agreed {
        pads: pads.len(),
        vias: vias.len(),
        bare: bare.len(),
    }
}
