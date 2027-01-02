//! What a maker needs of a board: Gerber for each layer, Excellon for the
//! holes, where each part goes, and a KiCad board file for finishing it
//! elsewhere. All of it is text made from the board and its circuit, the
//! same bytes every time: no dates, no paths, no program's version.
//!
//! The copper written is the copper the rule check measures
//! ([`Board::copper`]): a round pad is a flash, a track and a long pad a
//! stroke of a round tool, a turned rectangle a region. A pour is its
//! outline, cut back from the edge, from holes and from every other net's
//! copper by the rule set's clearance, with clear polarity, and the
//! copper drawn after it.
//!
//! Lengths in the files are millimetres from the lower left corner of
//! the board's outline, Y upwards, as makers' tools expect; the board's
//! own Y grows downwards.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::rules::{Copper, Hardware};
use super::{Board, Key, Placed, Point, Zone, devices, said};
use crate::bom::csv_field as cell;
use crate::circuit::Circuit;
use crate::parts::Part;
use crate::results::{OperatingPoint, eng};

/// How far the solder mask stands back from a pad's copper.
pub const MASK_BACK: i32 = 50;
/// How wide a printed line is.
pub const PRINT_LINE: i32 = 150;
/// How tall a printed name is.
pub const PRINT_TALL: i32 = 1000;
/// How wide the line of the board's edge is drawn.
pub const EDGE_LINE: i32 = 100;

/// One file of a board's fabrication set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FabFile {
    /// What follows the board's name in the file's: `-F_Cu.gbr`.
    pub ending: String,
    /// What it is, in a line.
    pub about: String,
    pub text: String,
}

type P = [f64; 2];

/// From the board's micrometres, Y down, to a file's nanometres, Y up.
#[derive(Clone, Copy)]
struct Frame {
    left: f64,
    bottom: f64,
}

impl Frame {
    fn at(self, p: P) -> [i64; 2] {
        [
            ((p[0] - self.left) * 1000.0).round() as i64,
            ((self.bottom - p[1]) * 1000.0).round() as i64,
        ]
    }

    /// In millimetres, to the micrometre.
    fn mm(self, p: Point) -> [String; 2] {
        let [x, y] = self.at([f64::from(p[0]), f64::from(p[1])]);
        [thousandths(x / 1000), thousandths(y / 1000)]
    }
}

/// Micrometres as millimetres with three decimals.
fn thousandths(um: i64) -> String {
    let sign = if um < 0 { "-" } else { "" };
    format!("{sign}{}.{:03}", um.abs() / 1000, um.abs() % 1000)
}

/// One Gerber file as it is drawn.
struct Gerber {
    frame: Frame,
    /// The round tools, by diameter in nanometres.
    tools: Vec<i64>,
    body: String,
    chosen: Option<usize>,
    dark: bool,
}

impl Gerber {
    fn new(frame: Frame) -> Self {
        Self {
            frame,
            tools: Vec::new(),
            body: String::new(),
            chosen: None,
            dark: true,
        }
    }

    fn tool(&mut self, diameter: f64) {
        let wanted = (diameter * 1000.0).round() as i64;
        let index = self
            .tools
            .iter()
            .position(|known| *known == wanted)
            .unwrap_or_else(|| {
                self.tools.push(wanted);
                self.tools.len() - 1
            });
        if self.chosen != Some(index) {
            let _ = writeln!(self.body, "D{}*", index + 10);
            self.chosen = Some(index);
        }
    }

    fn polarity(&mut self, dark: bool) {
        if self.dark != dark {
            self.body
                .push_str(if dark { "%LPD*%\n" } else { "%LPC*%\n" });
            self.dark = dark;
        }
    }

    fn go(&mut self, p: P, code: &str) {
        let [x, y] = self.frame.at(p);
        let _ = writeln!(self.body, "X{x}Y{y}{code}*");
    }

    fn flash(&mut self, p: P, diameter: f64) {
        self.tool(diameter);
        self.go(p, "D03");
    }

    fn stroke(&mut self, a: P, b: P, diameter: f64) {
        self.tool(diameter);
        self.go(a, "D02");
        self.go(b, "D01");
    }

    fn region(&mut self, corners: &[P]) {
        let Some(first) = corners.first() else {
            return;
        };
        self.body.push_str("G36*\n");
        self.go(*first, "D02");
        for corner in &corners[1..] {
            self.go(*corner, "D01");
        }
        self.go(*first, "D01");
        self.body.push_str("G37*\n");
    }

    /// A piece of copper, grown by so much.
    fn piece(&mut self, copper: &Copper, grown: f64) {
        let across = 2.0 * (copper.r + grown);
        match copper.core.as_slice() {
            [one] => self.flash(*one, across),
            [a, b] => self.stroke(*a, *b, across),
            corners => {
                self.region(corners);
                if across > 0.0 {
                    for index in 0..corners.len() {
                        self.stroke(corners[index], corners[(index + 1) % corners.len()], across);
                    }
                }
            }
        }
    }

    /// Words in strokes, their middle at a point, turned and mirrored.
    fn words(&mut self, text: &str, middle: P, tall: f64, turned: u16, mirrored: bool) {
        let unit = tall / 6.0;
        let count = text.chars().count() as f64;
        let (sin, cos) = f64::from(turned).to_radians().sin_cos();
        for (index, letter) in text.chars().enumerate() {
            let start = (index as f64 - count / 2.0) * 6.0 + 1.0;
            for run in strokes(letter.to_ascii_uppercase()).split('|') {
                let points: Vec<P> = run
                    .split_whitespace()
                    .filter_map(|pair| {
                        let (x, y) = pair.split_once(',')?;
                        let x = (start + x.parse::<f64>().ok()?) * unit;
                        // The glyph's Y is upwards, the board's downwards.
                        let y = (3.0 - y.parse::<f64>().ok()?) * unit;
                        let x = if mirrored { -x } else { x };
                        Some([middle[0] + x * cos + y * sin, middle[1] - x * sin + y * cos])
                    })
                    .collect();
                for pair in points.windows(2) {
                    self.stroke(pair[0], pair[1], f64::from(PRINT_LINE));
                }
            }
        }
    }

    fn finished(self, function: &str) -> String {
        let mut text = format!(
            "%TF.GenerationSoftware,dreamer-audio,daudio*%\n%TF.SameCoordinates,Original*%\n\
             %TF.FileFunction,{function}*%\n%TF.FilePolarity,Positive*%\n%FSLAX46Y46*%\n%MOMM*%\n\
             G01*\n%LPD*%\n"
        );
        for (index, tool) in self.tools.iter().enumerate() {
            let _ = writeln!(
                text,
                "%ADD{}C,{}.{:06}*%",
                index + 10,
                tool / 1_000_000,
                tool % 1_000_000
            );
        }
        text.push_str(&self.body);
        text.push_str("M02*\n");
        text
    }
}

/// A letter as runs of points on a grid four across and six up.
fn strokes(letter: char) -> &'static str {
    match letter {
        'A' => "0,0 0,4 2,6 4,4 4,0|0,2 4,2",
        'B' => "0,0 0,6 3,6 4,5 4,4 3,3 0,3|3,3 4,2 4,1 3,0 0,0",
        'C' => "4,5 3,6 1,6 0,5 0,1 1,0 3,0 4,1",
        'D' => "0,0 0,6 3,6 4,5 4,1 3,0 0,0",
        'E' => "4,0 0,0 0,6 4,6|0,3 3,3",
        'F' => "0,0 0,6 4,6|0,3 3,3",
        'G' => "4,5 3,6 1,6 0,5 0,1 1,0 3,0 4,1 4,3 2,3",
        'H' => "0,0 0,6|4,0 4,6|0,3 4,3",
        'I' => "1,0 3,0|2,0 2,6|1,6 3,6",
        'J' => "0,1 1,0 3,0 4,1 4,6",
        'K' => "0,0 0,6|4,6 0,2|1,3 4,0",
        'L' => "0,6 0,0 4,0",
        'M' => "0,0 0,6 2,3 4,6 4,0",
        'N' => "0,0 0,6 4,0 4,6",
        'O' | '0' => "1,0 0,1 0,5 1,6 3,6 4,5 4,1 3,0 1,0",
        'P' => "0,0 0,6 3,6 4,5 4,4 3,3 0,3",
        'Q' => "1,0 0,1 0,5 1,6 3,6 4,5 4,1 3,0 1,0|2,2 4,0",
        'R' => "0,0 0,6 3,6 4,5 4,4 3,3 0,3|2,3 4,0",
        'S' => "4,5 3,6 1,6 0,5 0,4 1,3 3,3 4,2 4,1 3,0 1,0 0,1",
        '5' => "4,6 0,6 0,3 3,3 4,2 4,1 3,0 1,0 0,1",
        'T' => "0,6 4,6|2,6 2,0",
        'U' => "0,6 0,1 1,0 3,0 4,1 4,6",
        'V' => "0,6 2,0 4,6",
        'W' => "0,6 1,0 2,3 3,0 4,6",
        'X' => "0,0 4,6|0,6 4,0",
        'Y' => "0,6 2,3 4,6|2,3 2,0",
        'Z' => "0,6 4,6 0,0 4,0",
        '1' => "1,5 2,6 2,0|1,0 3,0",
        '2' => "0,5 1,6 3,6 4,5 4,4 0,0 4,0",
        '3' => "0,5 1,6 3,6 4,5 4,4 3,3 2,3|3,3 4,2 4,1 3,0 1,0 0,1",
        '4' => "3,0 3,6 0,2 4,2",
        '6' => "4,5 3,6 1,6 0,5 0,1 1,0 3,0 4,1 4,2 3,3 0,3",
        '7' => "0,6 4,6 2,0",
        '8' => "1,3 0,4 0,5 1,6 3,6 4,5 4,4 3,3 1,3 0,2 0,1 1,0 3,0 4,1 4,2 3,3",
        '9' => "0,1 1,0 3,0 4,1 4,5 3,6 1,6 0,5 0,4 1,3 4,3",
        '-' => "0,3 4,3",
        '_' => "0,0 4,0",
        '.' => "2,0 2,1",
        '+' => "0,3 4,3|2,1 2,5",
        '/' => "0,0 4,6",
        ' ' => "",
        _ => "0,0 0,6 4,6 4,0 0,0",
    }
}

/// A hole to drill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Drilled {
    pub drill: i32,
    pub at: Point,
    /// Whether its wall is copper: a pad's or a via's.
    pub plated: bool,
}

/// A length in millimetres as a KiCad file writes it.
fn k(um: i32) -> String {
    let text = thousandths(i64::from(um));
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// A text between quotes in a KiCad file.
fn quoted(text: &str) -> String {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if c == '"' { '\'' } else { c })
        .collect();
    format!("\"{}\"", clean.replace('\\', "/"))
}

impl Board {
    /// Every hole of the board, the smallest first.
    pub fn drilled(&self, circuit: &Circuit, catalogue: &[Part]) -> Vec<Drilled> {
        let mut holes = Vec::new();
        for pad in self.pads(circuit, catalogue) {
            if pad.drill > 0 {
                holes.push(Drilled {
                    drill: pad.drill,
                    at: pad.at,
                    plated: true,
                });
            }
        }
        for via in &self.vias {
            holes.push(Drilled {
                drill: via.drill,
                at: via.at,
                plated: true,
            });
        }
        for (placed, hole) in self.mounting() {
            let _ = placed;
            holes.push(hole);
        }
        for hole in &self.holes {
            holes.push(Drilled {
                drill: hole.drill,
                at: hole.at,
                plated: hole.plated,
            });
        }
        holes.sort();
        holes
    }

    /// The holes without copper that footprints bring.
    fn mounting(&self) -> Vec<(&Placed, Drilled)> {
        let mut holes = Vec::new();
        for placed in &self.parts {
            let Some(footprint) = self.footprint(&placed.footprint) else {
                continue;
            };
            for hole in &footprint.holes {
                if let Some(at) = placed.point([hole[0], hole[1]]) {
                    holes.push((
                        placed,
                        Drilled {
                            drill: hole[2],
                            at,
                            plated: false,
                        },
                    ));
                }
            }
        }
        holes
    }

    fn frame(&self) -> Frame {
        let [left, _, _, bottom] = self.extent().unwrap_or([0, 0, 0, 0]);
        Frame {
            left: f64::from(left),
            bottom: f64::from(bottom),
        }
    }

    /// Why the board cannot be given to a maker as it is, if it cannot.
    fn unmakeable(&self) -> Option<String> {
        if self.strips.is_some() {
            return Some(
                "a stripboard is built by hand from its list (`daudio board strips`), not made \
                 from files"
                    .to_owned(),
            );
        }
        if self.outline.len() < 3 {
            return Some(
                "the board has no outline yet: `daudio board outline` or `enclosure` gives it one"
                    .to_owned(),
            );
        }
        None
    }

    /// The files a maker takes: Gerber for each layer of copper, the
    /// mask and the print of each side and the edge, the two drill
    /// files, and where each part goes.
    pub fn fabrication(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
    ) -> Result<Vec<FabFile>, String> {
        self.fabrication_at(circuit, catalogue, None)
    }

    /// How far a pour is held back from the board's edge and from a
    /// screw in one of its holes, over what those keep themselves: what
    /// its net's voltage from the ground asks. Nothing where no voltage
    /// of the net is known.
    fn pour_from_ground(
        &self,
        circuit: &Circuit,
        rest: Option<&OperatingPoint>,
        zone: &Zone,
    ) -> i32 {
        self.span_of(circuit, rest, &zone.net)
            .map_or(0, |span| self.spacing_asked(span.from_ground()).distance)
    }

    /// How far a pour is held back from a piece of another net's copper:
    /// the rule set's clearance, and what the voltage between the two
    /// nets asks where that is known and more. With it, the voltage
    /// that asked more.
    fn pour_from_net(
        &self,
        circuit: &Circuit,
        rest: Option<&OperatingPoint>,
        zone: &Zone,
        other: Option<&str>,
    ) -> (i32, Option<f64>) {
        let clearance = self.rules.set().clearance;
        let between = self
            .span_of(circuit, rest, &zone.net)
            .zip(other.and_then(|other| self.span_of(circuit, rest, other)))
            .map(|(own, other)| own.between(&other))
            .filter(|between| between.is_finite());
        match between.map(|between| (self.spacing_asked(between).distance, between)) {
            Some((asked, between)) if asked > clearance => (asked, Some(between)),
            _ => (clearance, None),
        }
    }

    /// How far a pour is held back from a part's own metal that is no
    /// pad of a net, over what the rules keep from it anyway: what the
    /// voltage between the pour's net and the metal asks. Nothing where
    /// the metal is on the pour's net, where it stands clear of the
    /// board by as much, or where a voltage is not known.
    fn pour_from_hardware(
        &self,
        circuit: &Circuit,
        rest: Option<&OperatingPoint>,
        zone: &Zone,
        hardware: &Hardware,
    ) -> Option<(i32, f64)> {
        if hardware.net.as_deref() == Some(zone.net.as_str()) {
            return None;
        }
        let own = self.span_of(circuit, rest, &zone.net)?;
        let its = self.hardware_span(circuit, rest, hardware)?;
        let between = own.between(&its);
        let asked = self.spacing_asked(between).distance;
        (between.is_finite() && asked > 0 && hardware.stands < asked).then_some((asked, between))
    }

    /// The files a maker takes, where the circuit's run at rest is
    /// known: a pour is then held back from other nets' copper, from the
    /// edge, from screws and from the parts' own metal by what the
    /// voltage between them asks, as the check holds tracks to, where
    /// that is more than the rules' own distances.
    pub fn fabrication_at(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        rest: Option<&OperatingPoint>,
    ) -> Result<Vec<FabFile>, String> {
        if let Some(why) = self.unmakeable() {
            return Err(why);
        }
        let frame = self.frame();
        let copper = self.copper(circuit, catalogue);
        let hardware = self.hardware(circuit, catalogue, &copper);
        let layers = self.layer_names();
        let rules = self.rules.set();
        let holes = self.drilled(circuit, catalogue);
        let outline: Vec<P> = self
            .outline
            .iter()
            .map(|point| [f64::from(point[0]), f64::from(point[1])])
            .collect();
        let mut files = Vec::new();
        for (index, layer) in layers.iter().enumerate() {
            let bit = 1u8 << index;
            let mut gerber = Gerber::new(frame);
            for zone in self.zones.iter().filter(|zone| &zone.layer == layer) {
                let corners: Vec<P> = zone
                    .outline
                    .iter()
                    .map(|point| [f64::from(point[0]), f64::from(point[1])])
                    .collect();
                gerber.polarity(true);
                gerber.region(&corners);
                gerber.polarity(false);
                // Back from the edge, from holes with no copper, and
                // from every other net's copper: by the rules, and by
                // what the voltage asks where that is known and more.
                let from_ground = self.pour_from_ground(circuit, rest, zone);
                for at in 0..outline.len() {
                    gerber.stroke(
                        outline[at],
                        outline[(at + 1) % outline.len()],
                        2.0 * f64::from(rules.edge.max(from_ground)),
                    );
                }
                // A hole of the board's own keeps what it says clear,
                // plated or not: it has no copper for the pour to be
                // cut back from.
                let own = |at: Point| self.holes.iter().find(|hole| hole.at == at);
                for hole in &holes {
                    // A screw fills the hole and what it keeps clear.
                    let back = match own(hole.at) {
                        Some(own) => own.keeps(rules.edge).max(if from_ground > 0 {
                            own.clear + from_ground
                        } else {
                            0
                        }),
                        None if !hole.plated => rules.edge,
                        None => continue,
                    };
                    gerber.flash(
                        [f64::from(hole.at[0]), f64::from(hole.at[1])],
                        f64::from(hole.drill + 2 * back),
                    );
                }
                for piece in &copper {
                    if piece.layers & bit != 0 && piece.net.as_deref() != Some(zone.net.as_str()) {
                        let (back, _) =
                            self.pour_from_net(circuit, rest, zone, piece.net.as_deref());
                        gerber.piece(piece, f64::from(back));
                    }
                }
                // A part's own metal that is no pad of a net.
                for metal in &hardware {
                    if metal.shape.layers & bit != 0
                        && let Some((back, _)) = self.pour_from_hardware(circuit, rest, zone, metal)
                    {
                        gerber.piece(&metal.shape, f64::from(back));
                    }
                }
                // And out of what is kept free of pours.
                for keepout in self.keepouts.iter().filter(|keepout| keepout.no_pour) {
                    let [l, t, r, b] = keepout.area.map(f64::from);
                    gerber.region(&[[l, t], [r, t], [r, b], [l, b]]);
                }
            }
            gerber.polarity(true);
            for piece in copper.iter().filter(|piece| piece.layers & bit != 0) {
                gerber.piece(piece, 0.0);
            }
            let (name, function) = if index == 0 {
                ("F_Cu".to_owned(), format!("Copper,L{},Top", index + 1))
            } else if index + 1 == layers.len() {
                ("B_Cu".to_owned(), format!("Copper,L{},Bot", index + 1))
            } else {
                (
                    format!("In{index}_Cu"),
                    format!("Copper,L{},Inr", index + 1),
                )
            };
            files.push(FabFile {
                ending: format!("-{name}.gbr"),
                about: format!("the copper of the layer {layer}"),
                text: gerber.finished(&function),
            });
        }
        // The mask: open over every pad of the side, a little wider.
        for (side, bit, name, function) in [
            ("front", 1u8, "F_Mask", "Soldermask,Top"),
            (
                "back",
                1u8 << (layers.len() - 1),
                "B_Mask",
                "Soldermask,Bot",
            ),
        ] {
            let mut gerber = Gerber::new(frame);
            for piece in &copper {
                if piece.kind == super::rules::Kind::Pad && piece.layers & bit != 0 {
                    gerber.piece(piece, f64::from(MASK_BACK));
                }
            }
            files.push(FabFile {
                ending: format!("-{name}.gbr"),
                about: format!("where the {side}'s solder mask is open"),
                text: gerber.finished(function),
            });
        }
        // What is printed: outlines and names.
        for (side, name, function) in [
            ("front", "F_Silk", "Legend,Top"),
            ("back", "B_Silk", "Legend,Bot"),
        ] {
            let mut gerber = Gerber::new(frame);
            let on = |p: Point| [f64::from(p[0]), f64::from(p[1])];
            for (of, placed) in self.parts.iter().enumerate() {
                if placed.side != side {
                    continue;
                }
                for [a, b] in self.outline_strokes(of) {
                    gerber.stroke(a, b, f64::from(PRINT_LINE));
                }
            }
            // Each name where it is clear of everything else; one with
            // no clear room is left out, and said with the files.
            let print = self.print(side);
            for printed in &print.names {
                gerber.words(
                    &printed.name,
                    on(printed.at),
                    f64::from(PRINT_TALL),
                    0,
                    side == "back",
                );
            }
            for text in self.texts.iter().filter(|text| text.side == side) {
                gerber.words(
                    &text.text,
                    [f64::from(text.at[0]), f64::from(text.at[1])],
                    f64::from(text.size),
                    text.rot,
                    side == "back",
                );
            }
            files.push(FabFile {
                ending: format!("-{name}.gbr"),
                about: if print.unplaced.is_empty() {
                    format!("what is printed on the {side}")
                } else {
                    format!(
                        "what is printed on the {side}; not printed, for want of room clear of \
                         pads, holes, outlines and other names: {}",
                        print.unplaced.join(", ")
                    )
                },
                text: gerber.finished(function),
            });
        }
        let mut edge = Gerber::new(frame);
        for at in 0..outline.len() {
            edge.stroke(
                outline[at],
                outline[(at + 1) % outline.len()],
                f64::from(EDGE_LINE),
            );
        }
        files.push(FabFile {
            ending: "-Edge_Cuts.gbr".to_owned(),
            about: "the board's edge".to_owned(),
            text: edge.finished("Profile,NP"),
        });
        for (plated, name, function, about) in [
            (
                true,
                "PTH",
                format!("Plated,1,{},PTH", layers.len()),
                "the holes with copper walls: pads' and vias'",
            ),
            (
                false,
                "NPTH",
                format!("NonPlated,1,{},NPTH", layers.len()),
                "the holes without copper: for screws and standoffs",
            ),
        ] {
            let of_kind: Vec<&Drilled> =
                holes.iter().filter(|hole| hole.plated == plated).collect();
            // A drill file with no hole in it is a file a maker's reader
            // warns of: it is not written, and that is said.
            if of_kind.is_empty() {
                continue;
            }
            let sizes: BTreeSet<i32> = of_kind.iter().map(|hole| hole.drill).collect();
            let mut text = format!(
                "M48\n; DRILL file, dreamer-audio\n; #@! TF.FileFunction,{function}\nFMAT,2\n\
                 METRIC\n"
            );
            for (index, size) in sizes.iter().enumerate() {
                let _ = writeln!(text, "T{}C{}", index + 1, thousandths(i64::from(*size)));
            }
            text.push_str("%\nG90\nG05\n");
            for (index, size) in sizes.iter().enumerate() {
                let _ = writeln!(text, "T{}", index + 1);
                for hole in of_kind.iter().filter(|hole| hole.drill == *size) {
                    let [x, y] = frame.mm(hole.at);
                    let _ = writeln!(text, "X{x}Y{y}");
                }
            }
            text.push_str("T0\nM30\n");
            files.push(FabFile {
                ending: format!("-{name}.drl"),
                about: about.to_owned(),
                text,
            });
        }
        files.push(FabFile {
            ending: "-place.csv".to_owned(),
            about: "where each part goes, for a machine that places them".to_owned(),
            text: self.placement(circuit),
        });
        Ok(files)
    }

    /// What is to be said with the files: which was not written, and why.
    pub fn fabrication_said(&self, circuit: &Circuit, catalogue: &[Part]) -> Vec<String> {
        self.fabrication_said_at(circuit, catalogue, None)
    }

    /// What is to be said with the files made where the run at rest is
    /// known: also how far each pour was held back for voltage, and
    /// which pour's voltage is not known.
    pub fn fabrication_said_at(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        rest: Option<&OperatingPoint>,
    ) -> Vec<String> {
        let mut notes = self.fabrication_said_plain(circuit, catalogue);
        if self.unmakeable().is_some() {
            return notes;
        }
        let copper = self.copper(circuit, catalogue);
        let hardware = self.hardware(circuit, catalogue, &copper);
        let layers = self.layer_names();
        let rules = self.rules.set();
        for zone in &self.zones {
            let Some(bit) = layers
                .iter()
                .position(|layer| layer == &zone.layer)
                .map(|index| 1u8 << index)
            else {
                continue;
            };
            if self.span_of(circuit, rest, &zone.net).is_none() {
                notes.push(format!(
                    "the pour of {} on the {} is held back from other copper by the rules' {} \
                     alone: nothing is known of its voltage{}",
                    zone.net,
                    zone.layer,
                    said(rules.clearance),
                    if rest.is_none() {
                        ", since the circuit was not run at rest; `daudio board volts` says a \
                         net's"
                    } else {
                        "; `daudio board volts` says a net's"
                    }
                ));
                continue;
            }
            let mut held: Vec<String> = Vec::new();
            // The most another net asks, with whose it is.
            let most = copper
                .iter()
                .filter(|piece| {
                    piece.layers & bit != 0 && piece.net.as_deref() != Some(zone.net.as_str())
                })
                .filter_map(|piece| {
                    let (back, between) =
                        self.pour_from_net(circuit, rest, zone, piece.net.as_deref());
                    Some((back, between?, piece.net.clone()?))
                })
                .max_by(|a, b| a.0.cmp(&b.0).then(b.2.cmp(&a.2)));
            if let Some((back, between, net)) = most {
                held.push(format!(
                    "up to {} from other nets' copper ({} from {net})",
                    said(back),
                    eng(between, "V")
                ));
            }
            let from_ground = self.pour_from_ground(circuit, rest, zone);
            if from_ground > rules.edge {
                held.push(format!("{} from the board's edge", said(from_ground)));
            }
            if from_ground > 0 && !self.holes.is_empty() {
                held.push(format!(
                    "{} from what a screw in one of the board's holes takes",
                    said(from_ground)
                ));
            }
            let metal = hardware
                .iter()
                .filter(|metal| metal.shape.layers & bit != 0)
                .filter_map(|metal| {
                    self.pour_from_hardware(circuit, rest, zone, metal)
                        .map(|(back, _)| (back, metal.owner.clone()))
                })
                .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
            if let Some((back, owner)) = metal {
                held.push(format!(
                    "up to {} from the parts' own metal (that of {owner})",
                    said(back)
                ));
            }
            if !held.is_empty() {
                notes.push(format!(
                    "the pour of {} on the {} is held back for its voltage, by what the check \
                     asks of a track: {}",
                    zone.net,
                    zone.layer,
                    held.join(", ")
                ));
            }
            let kept: Vec<&str> = self
                .keepouts
                .iter()
                .filter(|keepout| keepout.no_pour)
                .map(|keepout| keepout.name.as_str())
                .collect();
            if !kept.is_empty() {
                notes.push(format!(
                    "the pour of {} on the {} is kept out of {}",
                    zone.net,
                    zone.layer,
                    kept.join(", ")
                ));
            }
        }
        notes
    }

    fn fabrication_said_plain(&self, circuit: &Circuit, catalogue: &[Part]) -> Vec<String> {
        let mut said = Vec::new();
        if self.unmakeable().is_some() {
            return said;
        }
        let holes = self.drilled(circuit, catalogue);
        for (plated, name, what) in [
            (true, "PTH", "with copper walls"),
            (false, "NPTH", "without copper"),
        ] {
            if !holes.iter().any(|hole| hole.plated == plated) {
                said.push(format!(
                    "no -{name}.drl is written: the board has no holes {what}"
                ));
            }
        }
        said
    }

    /// Where each part goes: its name, value, footprint, middle, turn
    /// and side. Wires' pads are no parts and are left out.
    pub fn placement(&self, circuit: &Circuit) -> String {
        let frame = self.frame();
        let values: BTreeMap<String, String> = devices(circuit)
            .into_iter()
            .map(|device| {
                let value = device
                    .components
                    .iter()
                    .find_map(|component| component.value.clone().or(component.part.clone()))
                    .unwrap_or_default();
                (device.reference, value)
            })
            .collect();
        let mut text = String::from("Designator,Value,Footprint,Mid X,Mid Y,Rotation,Layer\r\n");
        for placed in &self.parts {
            let (Some(Key::Part(reference)), Some(at)) = (placed.key(), placed.at) else {
                continue;
            };
            let [x, y] = frame.mm(at);
            let _ = write!(
                text,
                "{},{},{},{x},{y},{},{}\r\n",
                cell(reference),
                cell(values.get(reference).map_or("", String::as_str)),
                cell(&placed.footprint),
                placed.rot,
                if placed.side == "back" {
                    "bottom"
                } else {
                    "top"
                }
            );
        }
        text
    }

    /// The footprint each part of the circuit has on the board.
    pub fn footprint_of(&self) -> BTreeMap<String, String> {
        self.parts
            .iter()
            .filter_map(|placed| match placed.key() {
                Some(Key::Part(reference)) => {
                    Some((reference.to_owned(), placed.footprint.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// The board as a KiCad board file, for finishing it there. Each
    /// footprint is written where it is and as it is turned, so nothing
    /// in the file depends on how KiCad turns or mirrors one.
    pub fn kicad(&self, circuit: &Circuit, catalogue: &[Part]) -> Result<String, String> {
        self.kicad_at(circuit, catalogue, None)
    }

    /// The board as a KiCad board file where the run at rest is known:
    /// a pour's clearance is then the most its voltage asks to any other
    /// net's copper on its layer, since a zone there has one clearance
    /// for all.
    pub fn kicad_at(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        rest: Option<&OperatingPoint>,
    ) -> Result<String, String> {
        if let Some(why) = self.unmakeable() {
            return Err(why);
        }
        let pads = self.pads(circuit, catalogue);
        let mut nets: BTreeSet<&str> = BTreeSet::new();
        nets.extend(pads.iter().filter_map(|pad| pad.net.as_deref()));
        nets.extend(self.tracks.iter().map(|track| track.net.as_str()));
        nets.extend(self.vias.iter().map(|via| via.net.as_str()));
        nets.extend(self.zones.iter().map(|zone| zone.net.as_str()));
        let number: BTreeMap<&str, usize> = nets
            .iter()
            .enumerate()
            .map(|(index, net)| (*net, index + 1))
            .collect();
        let layers = self.layer_names();
        let copper_name = |layer: &str| -> String {
            match layers.iter().position(|known| known == layer) {
                Some(0) | None => "F.Cu".to_owned(),
                Some(index) if index + 1 == layers.len() => "B.Cu".to_owned(),
                Some(index) => format!("In{index}.Cu"),
            }
        };
        let mut count = 0u64;
        let mut stamp = || {
            count += 1;
            format!("(tstamp 00000000-0000-4000-8000-{count:012x})")
        };
        let mut text = String::from(
            "(kicad_pcb (version 20211014) (generator daudio)\n  (general (thickness 1.6))\n  \
             (paper \"A4\")\n  (layers\n",
        );
        for (index, _) in layers.iter().enumerate() {
            let (ordinal, name) = if index + 1 == layers.len() {
                (31, "B.Cu".to_owned())
            } else if index == 0 {
                (0, "F.Cu".to_owned())
            } else {
                (index, format!("In{index}.Cu"))
            };
            let _ = writeln!(text, "    ({ordinal} \"{name}\" signal)");
        }
        text.push_str(
            "    (36 \"B.SilkS\" user \"B.Silkscreen\")\n    (37 \"F.SilkS\" user \
             \"F.Silkscreen\")\n    (38 \"B.Mask\" user)\n    (39 \"F.Mask\" user)\n    (44 \
             \"Edge.Cuts\" user)\n    (46 \"B.CrtYd\" user \"B.Courtyard\")\n    (47 \"F.CrtYd\" \
             user \"F.Courtyard\")\n    (48 \"B.Fab\" user)\n    (49 \"F.Fab\" user)\n  )\n",
        );
        let _ = writeln!(
            text,
            "  (setup (pad_to_mask_clearance {}))\n  (net 0 \"\")",
            k(MASK_BACK)
        );
        for (net, index) in &number {
            let _ = writeln!(text, "  (net {index} {})", quoted(net));
        }
        let values: BTreeMap<String, String> = devices(circuit)
            .into_iter()
            .map(|device| {
                let value = device
                    .components
                    .iter()
                    .find_map(|component| component.value.clone().or(component.part.clone()))
                    .unwrap_or_default();
                (device.reference, value)
            })
            .collect();
        let prints = [self.print("front"), self.print("back")];
        for (of, placed) in self.parts.iter().enumerate() {
            let (Some(key), Some(at), Some(footprint)) =
                (placed.key(), placed.at, self.footprint(&placed.footprint))
            else {
                continue;
            };
            let back = placed.side == "back";
            let (side, other) = if back { ("B", "F") } else { ("F", "B") };
            let label = match key {
                Key::Part(name) | Key::Port(name) | Key::Pad(name) => name,
            };
            // Where a point of the footprint is from its middle, on the
            // board as it lies.
            let from = |local: Point| -> Point {
                let on = placed.point(local).unwrap_or(at);
                [on[0] - at[0], on[1] - at[1]]
            };
            let mirror = if back { " (justify mirror)" } else { "" };
            let _ = writeln!(
                text,
                "  (footprint {} (layer \"{side}.Cu\")\n    (tedit 0) {}\n    (at {} {})",
                quoted(&format!("daudio:{}", placed.footprint)),
                stamp(),
                k(at[0]),
                k(at[1])
            );
            // The name where the print has it, on each side the thing
            // has pads on; one that found no room is there, hidden.
            let printed = |side: usize| {
                prints[side]
                    .names
                    .iter()
                    .find(|printed| printed.of == of)
                    .map(|printed| [printed.at[0] - at[0], printed.at[1] - at[1]])
            };
            let own = printed(usize::from(back));
            let named = own.unwrap_or([0, 0]);
            let _ = writeln!(
                text,
                "    (fp_text reference {} (at {} {}) (layer \"{side}.SilkS\"){}\n      (effects \
                 (font (size 1 1) (thickness 0.15)){mirror}) {})",
                quoted(label),
                k(named[0]),
                k(named[1]),
                if own.is_some() { "" } else { " hide" },
                stamp()
            );
            if let Some(beyond) = printed(usize::from(!back)) {
                let _ = writeln!(
                    text,
                    "    (fp_text user {} (at {} {}) (layer \"{other}.SilkS\")\n      (effects \
                     (font (size 1 1) (thickness 0.15)){}) {})",
                    quoted(label),
                    k(beyond[0]),
                    k(beyond[1]),
                    if back { "" } else { " (justify mirror)" },
                    stamp()
                );
            }
            let value = match key {
                Key::Part(name) => values.get(name).cloned().unwrap_or_default(),
                Key::Port(_) | Key::Pad(_) => placed.footprint.clone(),
            };
            let _ = writeln!(
                text,
                "    (fp_text value {} (at {} {}) (layer \"{side}.Fab\") hide\n      (effects \
                 (font (size 1 1) (thickness 0.15)){mirror}) {})",
                quoted(&value),
                k(named[0]),
                k(named[1] + 1500),
                stamp()
            );
            for line in &footprint.lines {
                let (a, b) = (from([line[0], line[1]]), from([line[2], line[3]]));
                let _ = writeln!(
                    text,
                    "    (fp_line (start {} {}) (end {} {}) (layer \"{side}.SilkS\") (width {}) {})",
                    k(a[0]),
                    k(a[1]),
                    k(b[0]),
                    k(b[1]),
                    k(PRINT_LINE),
                    stamp()
                );
            }
            for circle in &footprint.circles {
                let middle = from([circle[0], circle[1]]);
                let _ = writeln!(
                    text,
                    "    (fp_circle (center {} {}) (end {} {}) (layer \"{side}.SilkS\") (width {}) \
                     (fill none) {})",
                    k(middle[0]),
                    k(middle[1]),
                    k(middle[0] + circle[2]),
                    k(middle[1]),
                    k(PRINT_LINE),
                    stamp()
                );
            }
            let [l, t, r, b] = footprint.courtyard;
            let corners = [[l, t], [r, t], [r, b], [l, b]].map(from);
            for index in 0..4 {
                let (a, b) = (corners[index], corners[(index + 1) % 4]);
                let _ = writeln!(
                    text,
                    "    (fp_line (start {} {}) (end {} {}) (layer \"{side}.CrtYd\") (width 0.05) {})",
                    k(a[0]),
                    k(a[1]),
                    k(b[0]),
                    k(b[1]),
                    stamp()
                );
            }
            let name = key.to_string();
            for pad in &footprint.pads {
                let on = from(pad.at);
                // Turned a quarter, a pad is as wide as it was tall.
                let size = if placed.rot % 180 == 90 {
                    [pad.size[1], pad.size[0]]
                } else {
                    pad.size
                };
                let shape = match pad.shape.as_str() {
                    "rect" => "rect",
                    "oval" => "oval",
                    _ => "circle",
                };
                let net = pads
                    .iter()
                    .find(|known| known.of == name && known.pad == pad.name)
                    .and_then(|known| known.net.as_deref())
                    .and_then(|net| number.get(net).map(|index| (index, net)))
                    .map_or(String::new(), |(index, net)| {
                        format!(" (net {index} {})", quoted(net))
                    });
                let kind = if pad.drill > 0 {
                    format!(
                        "thru_hole {shape} (at {} {}) (size {} {}) (drill {}) (layers *.Cu *.Mask)",
                        k(on[0]),
                        k(on[1]),
                        k(size[0]),
                        k(size[1]),
                        k(pad.drill)
                    )
                } else {
                    format!(
                        "smd {shape} (at {} {}) (size {} {}) (layers \"{side}.Cu\" \"{side}.Mask\")",
                        k(on[0]),
                        k(on[1]),
                        k(size[0]),
                        k(size[1])
                    )
                };
                let _ = writeln!(
                    text,
                    "    (pad {} {kind}{net} {})",
                    quoted(&pad.name),
                    stamp()
                );
            }
            for hole in &footprint.holes {
                let on = from([hole[0], hole[1]]);
                let _ = writeln!(
                    text,
                    "    (pad \"\" np_thru_hole circle (at {} {}) (size {} {}) (drill {}) (layers \
                     *.Cu *.Mask) {})",
                    k(on[0]),
                    k(on[1]),
                    k(hole[2]),
                    k(hole[2]),
                    k(hole[2]),
                    stamp()
                );
            }
            text.push_str("  )\n");
        }
        for hole in &self.holes {
            let _ = writeln!(
                text,
                "  (footprint \"daudio:HOLE\" (layer \"F.Cu\")\n    (tedit 0) {}\n    (at {} {})\n    \
                 (pad \"\" {} circle (at 0 0) (size {} {}) (drill {}) (layers *.Cu \
                 *.Mask) {})\n  )",
                stamp(),
                k(hole.at[0]),
                k(hole.at[1]),
                if hole.plated {
                    "thru_hole"
                } else {
                    "np_thru_hole"
                },
                k(hole.drill),
                k(hole.drill),
                k(hole.drill),
                stamp()
            );
        }
        for index in 0..self.outline.len() {
            let (a, b) = (
                self.outline[index],
                self.outline[(index + 1) % self.outline.len()],
            );
            let _ = writeln!(
                text,
                "  (gr_line (start {} {}) (end {} {}) (layer \"Edge.Cuts\") (width {}) {})",
                k(a[0]),
                k(a[1]),
                k(b[0]),
                k(b[1]),
                k(EDGE_LINE),
                stamp()
            );
        }
        for words in &self.texts {
            let back = words.side == "back";
            let _ = writeln!(
                text,
                "  (gr_text {} (at {} {} {}) (layer \"{}.SilkS\") {}\n    (effects (font (size {} \
                 {}) (thickness 0.15)){}))",
                quoted(&words.text),
                k(words.at[0]),
                k(words.at[1]),
                words.rot,
                if back { "B" } else { "F" },
                stamp(),
                k(words.size),
                k(words.size),
                if back { " (justify mirror)" } else { "" }
            );
        }
        for track in &self.tracks {
            let Some(net) = number.get(track.net.as_str()) else {
                continue;
            };
            for pair in track.points.windows(2) {
                let _ = writeln!(
                    text,
                    "  (segment (start {} {}) (end {} {}) (width {}) (layer \"{}\") (net {net}) {})",
                    k(pair[0][0]),
                    k(pair[0][1]),
                    k(pair[1][0]),
                    k(pair[1][1]),
                    k(track.width),
                    copper_name(&track.layer),
                    stamp()
                );
            }
        }
        for via in &self.vias {
            let Some(net) = number.get(via.net.as_str()) else {
                continue;
            };
            let _ = writeln!(
                text,
                "  (via (at {} {}) (size {}) (drill {}) (layers \"F.Cu\" \"B.Cu\") (net {net}) {})",
                k(via.at[0]),
                k(via.at[1]),
                k(via.size),
                k(via.drill),
                stamp()
            );
        }
        let rules = self.rules.set();
        let copper = self.copper(circuit, catalogue);
        let layers = self.layer_names();
        let zone_clearance = |zone: &Zone| -> i32 {
            let bit = layers
                .iter()
                .position(|layer| layer == &zone.layer)
                .map_or(0, |index| 1u8 << index);
            copper
                .iter()
                .filter(|piece| {
                    piece.layers & bit != 0 && piece.net.as_deref() != Some(zone.net.as_str())
                })
                .map(|piece| {
                    self.pour_from_net(circuit, rest, zone, piece.net.as_deref())
                        .0
                })
                .fold(rules.clearance, i32::max)
        };
        for zone in &self.zones {
            let Some(net) = number.get(zone.net.as_str()) else {
                continue;
            };
            let _ = write!(
                text,
                "  (zone (net {net}) (net_name {}) (layer \"{}\") {} (hatch edge 0.508)\n    \
                 (connect_pads yes (clearance {}))\n    (min_thickness {})\n    (fill \
                 (thermal_gap 0.5) (thermal_bridge_width 0.5))\n    (polygon (pts",
                quoted(&zone.net),
                copper_name(&zone.layer),
                stamp(),
                k(zone_clearance(zone)),
                k(rules.track)
            );
            for point in &zone.outline {
                let _ = write!(text, " (xy {} {})", k(point[0]), k(point[1]));
            }
            text.push_str("))\n  )\n");
        }
        text.push_str(")\n");
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_written_to_the_micrometre() {
        assert_eq!(thousandths(12_700), "12.700");
        assert_eq!(thousandths(-5), "-0.005");
        assert_eq!(k(12_700), "12.7");
        assert_eq!(k(0), "0");
        assert_eq!(k(-2_540), "-2.54");
        assert_eq!(k(1_000), "1");
        assert_eq!(cell("4.7k, 1%"), "\"4.7k, 1%\"");
        assert_eq!(cell("=1+1"), "'=1+1");
        assert_eq!(quoted("a \"b\""), "\"a 'b'\"");
        let frame = Frame {
            left: 0.0,
            bottom: 40_000.0,
        };
        assert_eq!(frame.at([1_270.0, 38_730.0]), [1_270_000, 1_270_000]);
        assert_eq!(frame.mm([1_270, 38_730]), ["1.270", "1.270"]);
    }

    #[test]
    fn every_letter_a_name_can_have_is_drawn_inside_its_cell() {
        // No two letters or figures are drawn alike, but O and nought.
        let all: Vec<char> = "ABCDEFGHIJKLMNPQRSTUVWXYZ0123456789".chars().collect();
        for (index, one) in all.iter().enumerate() {
            for other in &all[index + 1..] {
                assert_ne!(strokes(*one), strokes(*other), "{one} and {other}");
            }
        }
        for letter in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.+/ ?".chars() {
            for run in strokes(letter).split('|').filter(|run| !run.is_empty()) {
                let points: Vec<(f64, f64)> = run
                    .split_whitespace()
                    .map(|pair| {
                        let (x, y) = pair.split_once(',').unwrap();
                        (x.parse().unwrap(), y.parse().unwrap())
                    })
                    .collect();
                assert!(points.len() >= 2, "{letter}: {run}");
                assert!(
                    points
                        .iter()
                        .all(|(x, y)| (0.0..=4.0).contains(x) && (0.0..=6.0).contains(y)),
                    "{letter}: {run}"
                );
            }
        }
    }
}
