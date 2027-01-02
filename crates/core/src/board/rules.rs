//! Whether a board can be made: its copper held to a set of rules.
//!
//! A rule set is what a maker can make: the least distance between
//! copper of two nets, the thinnest track, the smallest hole and the
//! ring of copper about it, how near the edge copper may come. The check
//! measures the board's copper as it is drawn, shape against shape, and
//! says each thing that breaks a rule with the place where it does.
//! Nothing here changes a board.
//!
//! The makers' figures are the ones their own pages gave on the day
//! written beside them; a maker changes them, so hold a board against
//! the maker's page before it is ordered.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::enclosure::controls_across_before;
use super::footprint::{By, on_wires, shipped_named, smaller_than_body};
use super::left::devices;
use super::{Board, Key, OffKey, Point, said};
use crate::circuit::{Circuit, Unit, parse_quantity};
use crate::parts::Part;
use crate::results::{OperatingPoint, eng};

/// What a maker can make, and the usual sizes to route with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleSet {
    pub name: &'static str,
    pub about: &'static str,
    /// Where the figures are from, and when they were read.
    pub source: &'static str,
    /// The least distance between copper of two nets.
    pub clearance: i32,
    /// The thinnest track.
    pub track: i32,
    /// The smallest hole.
    pub drill: i32,
    /// The least copper about a hole.
    pub ring: i32,
    /// The least distance from copper to the board's edge.
    pub edge: i32,
    /// The width a signal's track is given, and a supply's or the
    /// ground's.
    pub signal: i32,
    pub power: i32,
    /// A via's hole and its copper.
    pub via: [i32; 2],
}

/// The optional rules a board can ask for.
pub const OPTIONAL_RULES: [&str; 2] = ["star_ground", "separation"];

/// How far a supply's track keeps from a signal's, under `separation`.
pub const SEPARATION: i32 = 1_000;

/// The rule sets there are, the default first.
pub fn rule_sets() -> &'static [RuleSet] {
    const SETS: [RuleSet; 4] = [
        RuleSet {
            name: "default",
            about: "roomy enough for any maker and for soldering by hand",
            source: "ours: wider than every maker's least below",
            clearance: 250,
            track: 250,
            drill: 400,
            ring: 200,
            edge: 500,
            signal: 300,
            power: 600,
            via: [400, 800],
        },
        RuleSet {
            name: "jlcpcb",
            about: "JLCPCB, two layers, 1 oz",
            source: "jlcpcb.com/capabilities/pcb-capabilities, read 2026-12-26",
            clearance: 100,
            track: 100,
            drill: 150,
            ring: 180,
            edge: 200,
            signal: 300,
            power: 600,
            via: [400, 800],
        },
        RuleSet {
            name: "oshpark",
            about: "OSH Park, two layers",
            source: "docs.oshpark.com/services/two-layer, read 2026-12-26",
            clearance: 153,
            track: 153,
            drill: 254,
            ring: 127,
            edge: 381,
            signal: 300,
            power: 600,
            via: [400, 800],
        },
        RuleSet {
            name: "pcbway",
            about: "PCBWay, standard boards",
            source: "pcbway.com/capabilities.html, read 2026-12-26",
            clearance: 100,
            track: 100,
            drill: 150,
            ring: 150,
            edge: 250,
            signal: 300,
            power: 600,
            via: [400, 800],
        },
    ];
    &SETS
}

/// The rule set of a name, whatever its case.
pub fn rule_set_named(name: &str) -> Option<&'static RuleSet> {
    rule_sets()
        .iter()
        .find(|known| known.name.eq_ignore_ascii_case(name))
}

impl RuleSet {
    /// In a line.
    pub fn line(&self) -> String {
        format!(
            "{}: {}; clearance {}, track {}, hole {}, ring {}, edge {}; routes signals at {} and \
             supplies at {} ({})",
            self.name,
            self.about,
            said(self.clearance),
            said(self.track),
            said(self.drill),
            said(self.ring),
            said(self.edge),
            said(self.signal),
            said(self.power),
            self.source
        )
    }
}

/// The rules a board is held to: a set, the optional rules it asks for,
/// and the widths it gives its nets.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// A rule set's name; the default when none is said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<String>,
    /// Of [`OPTIONAL_RULES`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widths: Vec<WidthOf>,
    /// What a net is at, where the circuit does not say it: a winding's
    /// alternating voltage, a supply that is not modelled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub volts: Vec<VoltsOf>,
    /// A table of spacing for voltage that is held beside the tool's
    /// own: a standard's, as the user gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<Spacing>,
}

/// What a net is at, as the board says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoltsOf {
    pub net: String,
    /// As a schematic writes it: `450`, `6.3`, `-46V`.
    pub volts: String,
    /// Whether that is the root mean square of an alternating voltage
    /// about the ground's: the net is then taken by its peak, either
    /// way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ac: bool,
}

impl VoltsOf {
    /// The figure in volts, if it is one.
    pub fn figure(&self) -> Option<f64> {
        parse_quantity(&self.volts, Unit::Volt).filter(|volts| volts.abs() <= 1e4)
    }

    /// The least and the most the net is taken to be at.
    fn span(&self) -> Option<[f64; 2]> {
        let volts = self.figure()?;
        Some(if self.ac {
            let peak = volts.abs() * std::f64::consts::SQRT_2;
            [-peak, peak]
        } else {
            [volts, volts]
        })
    }
}

/// A table of the spacing a voltage asks, with the name its giver gave
/// it. Nothing here knows the standard: the rows are held as given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spacing {
    pub name: String,
    /// Up to so many volts, so many micrometres; by rising voltage.
    pub rows: Vec<[i32; 2]>,
}

impl Spacing {
    /// What is wrong with the table, if anything is.
    pub fn wrong(&self) -> Option<String> {
        if self.name.trim().is_empty() || self.name.chars().count() > 80 {
            return Some("a table of spacing has a name of up to 80 letters".to_owned());
        }
        if self.rows.is_empty() || self.rows.len() > 40 {
            return Some("a table of spacing has from 1 to 40 rows".to_owned());
        }
        if self
            .rows
            .iter()
            .any(|row| !(1..=10_000).contains(&row[0]) || !(1..=100_000).contains(&row[1]))
        {
            return Some(
                "a row of a table of spacing is up to so many volts, from 1 to 10000, and so \
                 many micrometres, from 1 to 100000"
                    .to_owned(),
            );
        }
        if self
            .rows
            .windows(2)
            .any(|pair| pair[0][0] >= pair[1][0] || pair[0][1] > pair[1][1])
        {
            return Some(
                "the rows of a table of spacing are by rising voltage, and no row asks less \
                 than the one before it"
                    .to_owned(),
            );
        }
        None
    }

    /// What the table asks for a voltage; nothing above its last row.
    pub fn asks(&self, volts: f64) -> Option<i32> {
        self.rows
            .iter()
            .find(|row| volts <= f64::from(row[0]))
            .map(|row| row[1])
    }
}

/// Where what a net is taken to be at is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Figure {
    /// It is the ground, or of its class.
    Ground,
    /// The run at rest.
    Rest,
    /// The run under signal, which took it farther than it rests.
    Swing,
    /// The board says it.
    Said,
}

/// The least and the most a net is taken to be at, and the figure that
/// took it farthest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub least: f64,
    pub most: f64,
    pub by: Figure,
}

impl Span {
    /// The most it is from the ground, either way.
    pub fn from_ground(&self) -> f64 {
        self.least.abs().max(self.most.abs())
    }

    /// The most two nets can be apart, if the farthest each goes is
    /// reached together.
    pub fn between(&self, other: &Self) -> f64 {
        (self.most - other.least).max(other.most - self.least)
    }

    /// Takes in another figure; it is this span's if it goes farther.
    fn with(mut self, [least, most]: [f64; 2], by: Figure) -> Self {
        if least < self.least || most > self.most {
            self.by = by;
        }
        self.least = self.least.min(least);
        self.most = self.most.max(most);
        self
    }

    /// As a message says it of a net: which figure, and what it is.
    pub fn said(&self, net: &str) -> String {
        let volts = if self.least == self.most {
            format!("at {}", eng(self.most, "V"))
        } else if self.least == -self.most {
            format!("up to {} either way", eng(self.most, "V"))
        } else {
            format!("from {} to {}", eng(self.least, "V"), eng(self.most, "V"))
        };
        match self.by {
            Figure::Ground => format!("{net} at the ground's"),
            Figure::Rest => format!("{net} {volts} at rest"),
            Figure::Swing => format!("{net} {volts} under signal"),
            Figure::Said => format!("{net} {volts} as the board says of it"),
        }
    }
}

/// What a voltage asks of the room about copper, and by which figure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub distance: i32,
    /// The distance as a message says it, with whose figure it is where
    /// a table was given.
    pub said: String,
}

/// The width the tracks of a net, or of every net of a class, are to
/// have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WidthOf {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    pub width: i32,
}

impl Rules {
    pub fn is_usual(&self) -> bool {
        *self == Self::default()
    }

    /// The set in force.
    pub fn set(&self) -> &'static RuleSet {
        self.set
            .as_deref()
            .and_then(rule_set_named)
            .unwrap_or(&rule_sets()[0])
    }
}

/// Something about the board that breaks a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fault {
    /// `unrouted`, `short`, `clearance`, `creepage`, `width`, `hole`,
    /// `ring`, `edge`, `keepout`, `courtyard`, `rating`, `body`, `pour`,
    /// `panel`, `star_ground`, `separation`.
    pub rule: &'static str,
    /// What it is about: a net, a part, a footprint.
    pub about: String,
    /// Where, when it is at a place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<Point>,
    pub text: String,
}

impl Fault {
    fn new(rule: &'static str, about: impl Into<String>, at: Option<Point>, text: String) -> Self {
        Self {
            rule,
            about: about.into(),
            at,
            text: match at {
                Some(at) => format!("{text}, at {}", place(at)),
                None => text,
            },
        }
    }
}

/// A place in words: `12.7, 9 mm`.
pub(crate) fn place(at: Point) -> String {
    format!("{}, {}", said(at[0]).trim_end_matches(" mm"), said(at[1]))
}

/// What a piece of copper is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pad,
    Track,
    Via,
}

/// One piece of copper as it lies on the board: a point, a line or a
/// four-cornered shape, grown by a radius.
#[derive(Debug, Clone)]
pub struct Copper {
    pub kind: Kind,
    /// Its net; none for a pad nothing is connected to.
    pub net: Option<String>,
    /// Which thing of the board a pad belongs to, which track or via it
    /// is.
    pub of: usize,
    /// The layers it is on, a bit for each from the front.
    pub layers: u8,
    pub core: Vec<[f64; 2]>,
    pub r: f64,
    pub name: String,
    pub at: Point,
}

type P = [f64; 2];

/// Metal of a part that is on no net of its own: the screw in one of
/// its mounting holes, its body where that is metal, a lug that no pin
/// is on. It is on the chassis, at the ground's, unless the board says
/// which net the part's metal is on.
#[derive(Debug, Clone)]
pub struct Hardware {
    /// The part it is of, as it is named: `RV1`.
    pub owner: String,
    /// `a mounting hole`, `the metal body`, `a lug`.
    pub what: &'static str,
    /// Where it is, as a piece of copper is: its layers are the ones it
    /// bears on.
    pub shape: Copper,
    /// How far it stands off the board: a body on its pins.
    pub stands: i32,
    /// The net it is on, where the board says.
    pub net: Option<String>,
}

fn f(point: Point) -> P {
    [f64::from(point[0]), f64::from(point[1])]
}

fn point_segment(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dy * dy;
    let t = if length == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

fn crossing(a: P, b: P, c: P, d: P) -> bool {
    let side = |p: P, q: P, r: P| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let (d1, d2, d3, d4) = (side(c, d, a), side(c, d, b), side(a, b, c), side(a, b, d));
    (d1 * d2 < 0.0) && (d3 * d4 < 0.0)
}

fn segment_segment(a: P, b: P, c: P, d: P) -> f64 {
    if crossing(a, b, c, d) {
        return 0.0;
    }
    point_segment(a, c, d)
        .min(point_segment(b, c, d))
        .min(point_segment(c, a, b))
        .min(point_segment(d, a, b))
}

fn within(p: P, shape: &[P]) -> bool {
    if shape.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = shape.len() - 1;
    for i in 0..shape.len() {
        let (a, b) = (shape[i], shape[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// How far a point is inside a shape; less than nothing outside it.
pub(crate) fn inside_by(p: P, shape: &[P]) -> f64 {
    let least = sides(shape)
        .into_iter()
        .map(|(a, b)| point_segment(p, a, b))
        .fold(f64::INFINITY, f64::min);
    if within(p, shape) { least } else { -least }
}

fn sides(core: &[P]) -> Vec<(P, P)> {
    match core {
        [one] => vec![(*one, *one)],
        [a, b] => vec![(*a, *b)],
        many => (0..many.len())
            .map(|i| (many[i], many[(i + 1) % many.len()]))
            .collect(),
    }
}

/// The least room between a track or a via and something, by how far a
/// point is from that thing. It is taken where it is bare: not where it lies on a pad of its own net,
/// which is copper already and is held to the same itself. Nothing for
/// one that is nowhere bare.
fn bare_gap(piece: &Copper, copper: &[Copper], from: impl Fn(P) -> f64) -> Option<f64> {
    /// How far apart a track is looked at.
    const EVERY: f64 = 100.0;
    let mut places: Vec<P> = Vec::new();
    match piece.core.as_slice() {
        [only] => places.push(*only),
        core => {
            for pair in core.windows(2) {
                let long = (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
                let steps = (long / EVERY).ceil().max(1.0) as usize;
                for step in 0..=steps {
                    let t = step as f64 / steps as f64;
                    places.push([
                        pair[0][0] + (pair[1][0] - pair[0][0]) * t,
                        pair[0][1] + (pair[1][1] - pair[0][1]) * t,
                    ]);
                }
            }
        }
    }
    let pads: Vec<&Copper> = copper
        .iter()
        .filter(|other| other.kind == Kind::Pad && other.net.is_some() && other.net == piece.net)
        .collect();
    places
        .into_iter()
        .filter(|place| !pads.iter().any(|pad| pad.away(*place) <= 0.0))
        .map(|place| from(place) - piece.r)
        .reduce(f64::min)
}

impl Copper {
    /// How far a point is from its copper; nothing or less when on it.
    pub fn away(&self, p: P) -> f64 {
        if within(p, &self.core) {
            return -self.r;
        }
        sides(&self.core)
            .into_iter()
            .map(|(a, b)| point_segment(p, a, b))
            .fold(f64::INFINITY, f64::min)
            - self.r
    }

    /// The room between two pieces; nothing or less when they touch.
    pub fn gap(&self, other: &Self) -> f64 {
        if self.core.iter().any(|p| within(*p, &other.core))
            || other.core.iter().any(|p| within(*p, &self.core))
        {
            return -self.r - other.r;
        }
        let mut least = f64::INFINITY;
        for (a, b) in sides(&self.core) {
            for (c, d) in sides(&other.core) {
                least = least.min(segment_segment(a, b, c, d));
            }
        }
        least - self.r - other.r
    }

    /// The box it lies in.
    pub fn bounds(&self) -> [f64; 4] {
        let mut bounds = [f64::INFINITY, f64::INFINITY, -f64::INFINITY, -f64::INFINITY];
        for p in &self.core {
            bounds = [
                bounds[0].min(p[0] - self.r),
                bounds[1].min(p[1] - self.r),
                bounds[2].max(p[0] + self.r),
                bounds[3].max(p[1] + self.r),
            ];
        }
        bounds
    }

    /// A place to point at where it is nearest to another.
    fn near(&self, other: &Self) -> Point {
        match (self.kind, other.kind) {
            (Kind::Track, Kind::Track) => {
                let mut best = (f64::INFINITY, self.core[0]);
                for p in &self.core {
                    let apart = other.away(*p);
                    if apart < best.0 {
                        best = (apart, *p);
                    }
                }
                for p in &other.core {
                    let apart = self.away(*p);
                    if apart < best.0 {
                        best = (apart, *p);
                    }
                }
                [best.1[0].round() as i32, best.1[1].round() as i32]
            }
            (Kind::Track, _) => other.at,
            _ => self.at,
        }
    }
}

/// The track width a current needs on an outer layer of 35 µm copper for
/// a rise of 10 °C, by IPC-2221's formula: I = 0.048 ΔT^0.44 A^0.725,
/// with A in square mils.
pub fn width_for_current(amperes: f64) -> i32 {
    if !amperes.is_finite() || amperes <= 0.0 {
        return 0;
    }
    let area = (amperes / (0.048 * 10f64.powf(0.44))).powf(1.0 / 0.725);
    // 35 µm is 1.378 mil; a mil is 25.4 µm.
    (area / 1.378 * 25.4).ceil() as i32
}

/// The spacing two bare conductors on the outside of a board need for
/// the voltage between them, after IPC-2221's table for uncoated outer
/// conductors.
pub fn spacing_for_voltage(volts: f64) -> i32 {
    let volts = volts.abs();
    match volts {
        v if v <= 30.0 => 100,
        v if v <= 150.0 => 600,
        v if v <= 300.0 => 1_250,
        v if v <= 500.0 => 2_500,
        v => 2_500 + ((v - 500.0) * 5.0).ceil() as i32,
    }
}

impl Board {
    /// The class of a net of the circuit: signal, supply or ground.
    fn class_of<'a>(circuit: &'a Circuit, net: &str) -> &'a str {
        circuit
            .nets
            .iter()
            .find(|known| known.name == net)
            .map_or("signal", |known| known.class.as_str())
    }

    /// The width the board says a net's tracks are to have, if it says.
    pub fn width_said(&self, circuit: &Circuit, net: &str) -> Option<i32> {
        let class = Self::class_of(circuit, net);
        self.rules
            .widths
            .iter()
            .find(|width| width.net.as_deref() == Some(net))
            .or_else(|| {
                self.rules
                    .widths
                    .iter()
                    .find(|width| width.class.as_deref() == Some(class))
            })
            .map(|width| width.width)
    }

    /// The width a new track of a net is given: what the board says, or
    /// the rule set's usual for its class.
    pub fn width_of(&self, circuit: &Circuit, net: &str) -> i32 {
        let set = self.rules.set();
        self.width_said(circuit, net).unwrap_or_else(|| {
            if Self::class_of(circuit, net) == "signal" {
                set.signal
            } else {
                set.power
            }
        })
    }

    /// The width a new track of a net is given where the run at rest is
    /// known: `width_of`, or what the net's current asks where that is
    /// more, as the check holds a track to it.
    pub fn width_at(&self, circuit: &Circuit, net: &str, rest: Option<&OperatingPoint>) -> i32 {
        let usual = self.width_of(circuit, net);
        let carrying = rest.map_or(0, |rest| {
            width_for_current(Self::current_of(circuit, rest, net))
        });
        usual.max(carrying)
    }

    /// What two nets are apart at rest, as the check takes it: the
    /// ground is at nothing, and a net the run does not have is not
    /// known.
    pub(crate) fn volts_at(circuit: &Circuit, rest: &OperatingPoint, net: &str) -> Option<f64> {
        if Self::class_of(circuit, net) == "ground" {
            return Some(0.0);
        }
        rest.nets.get(net).copied()
    }

    /// What a net is taken to be at when copper is spaced for its
    /// voltage: the ground at nothing; else where it rests, as far as
    /// it swings under signal where the run says, and what the board
    /// says of it, all together, so that no figure makes another's
    /// less. Nothing for a net of which none is known.
    pub fn span_of(
        &self,
        circuit: &Circuit,
        rest: Option<&OperatingPoint>,
        net: &str,
    ) -> Option<Span> {
        if Self::class_of(circuit, net) == "ground" {
            return Some(Span {
                least: 0.0,
                most: 0.0,
                by: Figure::Ground,
            });
        }
        let mut span: Option<Span> = None;
        let mut take = |figure: [f64; 2], by: Figure| {
            if figure[0].is_finite() && figure[1].is_finite() && figure[0] <= figure[1] {
                span = Some(match span {
                    Some(known) => known.with(figure, by),
                    None => Span {
                        least: figure[0],
                        most: figure[1],
                        by,
                    },
                });
            }
        };
        if let Some(rest) = rest {
            if let Some(volts) = rest.nets.get(net) {
                take([*volts, *volts], Figure::Rest);
            }
            if let Some(swing) = rest.swing.get(net) {
                take(*swing, Figure::Swing);
            }
        }
        if let Some(figure) = self
            .rules
            .volts
            .iter()
            .find(|known| known.net == net)
            .and_then(VoltsOf::span)
        {
            take(figure, Figure::Said);
        }
        span
    }

    /// The room a voltage asks about copper: the tool's own figure
    /// above 30 V, and the row of the table the board was given where
    /// it has one, the more of the two.
    pub fn spacing_asked(&self, volts: f64) -> Asked {
        let own = if volts > 30.0 {
            spacing_for_voltage(volts)
        } else {
            0
        };
        let Some(table) = &self.rules.spacing else {
            return Asked {
                distance: own,
                said: said(own),
            };
        };
        match table.asks(volts) {
            Some(given) if given >= own => Asked {
                distance: given,
                said: if own > 0 && own != given {
                    format!(
                        "{} by {} (ours asks {})",
                        said(given),
                        table.name,
                        said(own)
                    )
                } else {
                    format!("{} by {}", said(given), table.name)
                },
            },
            Some(given) => Asked {
                distance: own,
                said: format!(
                    "{} by our own figure ({} asks {})",
                    said(own),
                    table.name,
                    said(given)
                ),
            },
            None => Asked {
                distance: own,
                said: format!(
                    "{} by our own figure ({} stops at {} V)",
                    said(own),
                    table.name,
                    table.rows.last().map_or(0, |row| row[0])
                ),
            },
        }
    }

    /// What is to be known of how copper is spaced for voltage, where
    /// any of it is: whose figures they are, and which voltages were
    /// taken. Nothing where no net is far enough from another for it to
    /// ask anything.
    pub fn spacing_note(&self, circuit: &Circuit, rest: Option<&OperatingPoint>) -> Option<String> {
        let spans: Vec<Span> = super::left::nets(circuit)
            .into_iter()
            .filter_map(|net| self.span_of(circuit, rest, net))
            .collect();
        let far = spans.iter().any(|span| {
            spans
                .iter()
                .any(|other| self.spacing_asked(span.between(other)).distance > 0)
        });
        if !far {
            return None;
        }
        let count = |by: Figure| spans.iter().filter(|span| span.by == by).count();
        let mut taken = Vec::new();
        if rest.is_some() {
            taken.push("where it rests".to_owned());
        }
        match (
            rest.is_some_and(|rest| !rest.swing.is_empty()),
            count(Figure::Swing),
        ) {
            (true, swung) => taken.push(format!(
                "as far as it goes under the signal kept for the heat, which took {swung} of \
                 them farther than where they rest"
            )),
            (false, _) if rest.is_some() => taken.push(
                "nothing of how far it swings under signal, which no run gave: a signal kept \
                 for the heat gives it"
                    .to_owned(),
            ),
            _ => {}
        }
        if count(Figure::Said) > 0 || !self.rules.volts.is_empty() {
            taken.push(format!(
                "what the board says of {}",
                self.rules
                    .volts
                    .iter()
                    .map(|known| known.net.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        Some(format!(
            "spacing for voltage is by the tool's own figures, after IPC-2221's table for bare \
             conductors on the outside of a board: they are no safety standard's{}. A net is \
             taken by {}. The board's edge and a screw in one of its holes are taken to be at \
             the ground's",
            match &self.rules.spacing {
                Some(table) => format!(
                    ", and the table given as {} is held beside them as it was given",
                    table.name
                ),
                None => "; `daudio board spacing` holds a standard's table beside them".to_owned(),
            },
            taken.join(", ")
        ))
    }

    /// The metal of the parts that is no pad of a net: their mounting
    /// holes, their bodies where those are metal, and the pads of such
    /// a part that no pin is on. `copper` is the board's, as
    /// [`Board::copper`] gives it.
    pub fn hardware(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        copper: &[Copper],
    ) -> Vec<Hardware> {
        let layers = self.layer_names();
        let all = (1u8 << layers.len()) - 1;
        let mut found = Vec::new();
        let owners: Vec<String> = self
            .pads(circuit, catalogue)
            .into_iter()
            .map(|pad| pad.of)
            .collect();
        for placed in &self.parts {
            let (Some(footprint), Some(at), Some(key)) =
                (self.footprint(&placed.footprint), placed.at, placed.key())
            else {
                continue;
            };
            let owner = key.to_string();
            let piece = |name: &str, core: Vec<P>, r: f64, layers: u8, at: Point| Copper {
                kind: Kind::Pad,
                net: placed.metal.clone(),
                of: usize::MAX,
                layers,
                core,
                r,
                name: name.to_owned(),
                at,
            };
            for hole in &footprint.holes {
                if let Some(at) = placed.point([hole[0], hole[1]]) {
                    found.push(Hardware {
                        owner: owner.clone(),
                        what: "a mounting hole",
                        shape: piece(
                            "a mounting hole",
                            vec![f(at)],
                            f64::from(hole[2]) / 2.0,
                            all,
                            at,
                        ),
                        stands: 0,
                        net: placed.metal.clone(),
                    });
                }
            }
            let side = if placed.side == "back" {
                1u8 << (layers.len() - 1)
            } else {
                1
            };
            for [l, t, r, b] in &footprint.metal {
                let corners: Vec<P> = [[*l, *t], [*r, *t], [*r, *b], [*l, *b]]
                    .into_iter()
                    .filter_map(|corner| placed.point(corner))
                    .map(f)
                    .collect();
                if corners.len() == 4 {
                    found.push(Hardware {
                        owner: owner.clone(),
                        what: "the metal body",
                        shape: piece("the metal body", corners, 0.0, side, at),
                        stands: footprint.clear,
                        net: placed.metal.clone(),
                    });
                }
            }
            // A pad of such a part that no pin is on is a lug of its
            // body.
            if !footprint.metal.is_empty() {
                for (index, pad) in copper.iter().enumerate() {
                    if pad.kind == Kind::Pad
                        && pad.net.is_none()
                        && owners.get(index) == Some(&owner)
                    {
                        found.push(Hardware {
                            owner: owner.clone(),
                            what: "a lug",
                            shape: Copper {
                                net: placed.metal.clone(),
                                ..pad.clone()
                            },
                            stands: 0,
                            net: placed.metal.clone(),
                        });
                    }
                }
            }
        }
        found
    }

    /// What a part's metal is taken to be at: the ground's where the
    /// board says no net, the net's where it says one and anything is
    /// known of that net.
    pub fn hardware_span(
        &self,
        circuit: &Circuit,
        rest: Option<&OperatingPoint>,
        hardware: &Hardware,
    ) -> Option<Span> {
        match &hardware.net {
            None => Some(Span {
                least: 0.0,
                most: 0.0,
                by: Figure::Ground,
            }),
            Some(net) => self.span_of(circuit, rest, net),
        }
    }

    /// Every piece of copper on the board, as it lies.
    pub fn copper(&self, circuit: &Circuit, catalogue: &[Part]) -> Vec<Copper> {
        let layers = self.layer_names();
        let all = (1u8 << layers.len()) - 1;
        let bit = |layer: &str| {
            layers
                .iter()
                .position(|known| known == layer)
                .map_or(0, |index| 1u8 << index)
        };
        let mut copper = Vec::new();
        let mut owners: BTreeMap<String, usize> = BTreeMap::new();
        for pad in self.pads(circuit, catalogue) {
            let next = owners.len();
            let of = *owners.entry(pad.of.clone()).or_insert(next);
            let (sin, cos) = f64::from(pad.rot).to_radians().sin_cos();
            let sin = if pad.side == "back" { -sin } else { sin };
            // From the pad's own frame onto the board.
            let out = |x: f64, y: f64| -> P {
                [
                    f64::from(pad.at[0]) + x * cos + y * sin,
                    f64::from(pad.at[1]) - x * sin + y * cos,
                ]
            };
            let (hx, hy) = (f64::from(pad.size[0]) / 2.0, f64::from(pad.size[1]) / 2.0);
            let (core, r) = match pad.shape.as_str() {
                "rect" => (
                    vec![out(-hx, -hy), out(hx, -hy), out(hx, hy), out(-hx, hy)],
                    0.0,
                ),
                "oval" if hx > hy => (vec![out(-(hx - hy), 0.0), out(hx - hy, 0.0)], hy),
                "oval" if hy > hx => (vec![out(0.0, -(hy - hx)), out(0.0, hy - hx)], hx),
                _ => (vec![f(pad.at)], hx.min(hy)),
            };
            copper.push(Copper {
                kind: Kind::Pad,
                name: pad.name(),
                net: pad.net,
                of,
                layers: if pad.drill > 0 { all } else { bit(&pad.side) },
                core,
                r,
                at: pad.at,
            });
        }
        for (of, track) in self.tracks.iter().enumerate() {
            for pair in track.points.windows(2) {
                copper.push(Copper {
                    kind: Kind::Track,
                    name: format!("a track of {}", track.net),
                    net: Some(track.net.clone()),
                    of,
                    layers: bit(&track.layer),
                    core: vec![f(pair[0]), f(pair[1])],
                    r: f64::from(track.width) / 2.0,
                    at: pair[0],
                });
            }
        }
        for (of, via) in self.vias.iter().enumerate() {
            copper.push(Copper {
                kind: Kind::Via,
                name: format!("a via of {}", via.net),
                net: Some(via.net.clone()),
                of,
                layers: all,
                core: vec![f(via.at)],
                r: f64::from(via.size) / 2.0,
                at: via.at,
            });
        }
        copper
    }

    /// The most current a net carries at rest, as far as the run says:
    /// the most any one part on it carries, and for a supply or the
    /// ground half of what all its parts carry together.
    pub(crate) fn current_of(circuit: &Circuit, point: &OperatingPoint, net: &str) -> f64 {
        let mut most: f64 = 0.0;
        let mut sum = 0.0;
        for component in &circuit.components {
            let on = component
                .pins
                .values()
                .any(|known| known.as_deref() == Some(net));
            let current = point
                .components
                .get(&component.reference)
                .and_then(|reading| reading.current);
            if let (true, Some(current)) = (on, current) {
                most = most.max(current.abs());
                sum += current.abs();
            }
        }
        if Self::class_of(circuit, net) == "signal" {
            most
        } else {
            most.max(sum / 2.0)
        }
    }

    /// Everything about the board that breaks a rule, with the place.
    /// The run at rest, when there is one, gives the current a track
    /// must carry and the voltage two nets are apart.
    /// The controls that are where they were put while `POT-16` had its
    /// shaft 7.5 mm from its pins: each was put with that point under a
    /// hole of the box's face, in rows 21 mm apart, and the part's shaft
    /// is 16 mm from its pins.
    fn placed_for_the_figure_before(&self) -> Vec<Fault> {
        const BEFORE: i32 = 7_500;
        let (Some([left, top, right, _]), Some(_)) = (self.extent(), &self.enclosure) else {
            return Vec::new();
        };
        let Some(now) = self
            .footprint("POT-16")
            .and_then(|footprint| footprint.panel)
            .filter(|panel| panel[1] != -BEFORE)
        else {
            return Vec::new();
        };
        let controls = self
            .parts
            .iter()
            .filter(|placed| {
                !placed.footprint.starts_with("LED-")
                    && self
                        .footprint(&placed.footprint)
                        .is_some_and(|footprint| footprint.panel.is_some())
            })
            .count();
        let holes = controls_across_before(right - left, controls);
        let mut faults = Vec::new();
        for placed in &self.parts {
            let (Some(Key::Part(name)), Some(before)) =
                (placed.key(), placed.point([now[0], -BEFORE]))
            else {
                continue;
            };
            if placed.footprint != "POT-16"
                || !holes
                    .iter()
                    .any(|hole| [left + hole[0], top + hole[1]] == before)
            {
                continue;
            }
            faults.push(Fault::new(
                "panel",
                name,
                placed.point([now[0], now[1]]),
                format!(
                    "{name} is where it was put while POT-16 had its shaft {} from its pins, \
                     which no such part has: its shaft is {} from them (Taiwan Alpha, \
                     RV16AF-41), {} from the hole it was put under. Move it and route it \
                     again, or the enclosure's `refit` drills where its shaft is",
                    said(BEFORE),
                    said(-now[1]),
                    said(-now[1] - BEFORE)
                ),
            ));
        }
        faults
    }

    pub fn faults(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        point: Option<&OperatingPoint>,
    ) -> Vec<Fault> {
        if let Some(strips) = &self.strips {
            return self.strip_faults(strips, circuit, catalogue);
        }
        let set = self.rules.set();
        let mut faults = Vec::new();
        faults.extend(self.placed_for_the_figure_before());

        // Connections not made.
        let mut unrouted: BTreeMap<String, (usize, Point)> = BTreeMap::new();
        for wire in self.airwires(circuit, catalogue) {
            let entry = unrouted.entry(wire.net.clone()).or_insert((0, wire.a));
            entry.0 += 1;
        }
        for (net, (count, at)) in unrouted {
            faults.push(Fault::new(
                "unrouted",
                &net,
                Some(at),
                format!(
                    "net {net} has {count} connection{} not routed, the first",
                    if count == 1 { "" } else { "s" }
                ),
            ));
        }

        // Copper against copper.
        let copper = self.copper(circuit, catalogue);
        let span = |net: &Option<String>| -> Option<Span> {
            self.span_of(circuit, point, net.as_deref()?)
        };
        let separate = self.rules.also.iter().any(|rule| rule == "separation");
        // As far as any two nets of the board are to be apart.
        let spans: Vec<Span> = super::left::nets(circuit)
            .into_iter()
            .filter_map(|net| self.span_of(circuit, point, net))
            .collect();
        let farthest = spans
            .iter()
            .flat_map(|one| spans.iter().map(|two| one.between(two)))
            .fold(0.0, f64::max);
        let reach = f64::from(
            set.clearance
                .max(SEPARATION)
                .max(2_500)
                .max(self.spacing_asked(farthest).distance),
        );
        // The least gap of each pair of things, a track taken whole.
        let mut pairs: BTreeMap<(usize, usize), (f64, usize, usize)> = BTreeMap::new();
        let ident = |index: usize| -> usize {
            let piece = &copper[index];
            match piece.kind {
                Kind::Pad => index,
                Kind::Track => 1_000_000 + piece.of,
                Kind::Via => 2_000_000 + piece.of,
            }
        };
        let boxes: Vec<[f64; 4]> = copper.iter().map(Copper::bounds).collect();
        for a in 0..copper.len() {
            for b in a + 1..copper.len() {
                let (one, two) = (&copper[a], &copper[b]);
                if one.layers & two.layers == 0
                    || (one.net.is_some() && one.net == two.net)
                    || (one.kind == Kind::Pad && two.kind == Kind::Pad && one.of == two.of)
                {
                    continue;
                }
                let (p, q) = (boxes[a], boxes[b]);
                if p[0] > q[2] + reach
                    || q[0] > p[2] + reach
                    || p[1] > q[3] + reach
                    || q[1] > p[3] + reach
                {
                    continue;
                }
                let gap = one.gap(two);
                let key = (ident(a), ident(b));
                if pairs.get(&key).is_none_or(|known| gap < known.0) {
                    pairs.insert(key, (gap, a, b));
                }
            }
        }
        for (gap, a, b) in pairs.into_values() {
            let (one, two) = (&copper[a], &copper[b]);
            let (track, other) = if two.kind == Kind::Track {
                (two, one)
            } else {
                (one, two)
            };
            let at = Some(track.near(other));
            let netted = |piece: &Copper| match (&piece.net, piece.kind) {
                (Some(net), Kind::Pad) => format!("{} (net {net})", piece.name),
                (None, _) => format!("{} (on no net)", piece.name),
                _ => piece.name.clone(),
            };
            let about = track.net.clone().unwrap_or_else(|| track.name.clone());
            if gap <= 0.5 {
                faults.push(Fault::new(
                    "short",
                    about,
                    at,
                    format!("{} touches {}", netted(track), netted(other)),
                ));
                continue;
            }
            let spans = span(&track.net).zip(span(&other.net));
            let between = spans.map_or(0.0, |(a, b)| a.between(&b));
            let asked = self.spacing_asked(between);
            let creep = asked.distance;
            if gap < f64::from(set.clearance) {
                faults.push(Fault::new(
                    "clearance",
                    about,
                    at,
                    format!(
                        "{} is {} from {}, and the rules ask {}",
                        netted(track),
                        said(gap.floor() as i32),
                        netted(other),
                        said(set.clearance)
                    ),
                ));
            } else if gap < f64::from(creep) {
                faults.push(Fault::new(
                    "creepage",
                    about,
                    at,
                    format!(
                        "{} is {} from {} with {}, which asks {}",
                        netted(track),
                        said(gap.floor() as i32),
                        netted(other),
                        match spans {
                            // Both where they rest, as it always was
                            // said; else each net's figure by name.
                            Some((a, b)) if a.by > Figure::Rest || b.by > Figure::Rest => format!(
                                "up to {} between them ({}; {})",
                                eng(between, "V"),
                                a.said(track.net.as_deref().unwrap_or_default()),
                                b.said(other.net.as_deref().unwrap_or_default())
                            ),
                            _ => format!("{} between them at rest", eng(between, "V")),
                        },
                        asked.said
                    ),
                ));
            } else if separate
                && one.kind == Kind::Track
                && two.kind == Kind::Track
                && gap < f64::from(SEPARATION)
            {
                let classes = [one, two].map(|piece| {
                    piece
                        .net
                        .as_deref()
                        .map_or("signal", |net| Self::class_of(circuit, net))
                });
                if classes.contains(&"supply") && classes.contains(&"signal") {
                    faults.push(Fault::new(
                        "separation",
                        about,
                        at,
                        format!(
                            "{} runs {} from {}: a supply and a signal are to keep {} apart",
                            one.name,
                            said(gap.floor() as i32),
                            two.name,
                            said(SEPARATION)
                        ),
                    ));
                }
            }
        }

        // Each track's width.
        for track in &self.tracks {
            let said_width = self.width_said(circuit, &track.net);
            let amperes = point.map_or(0.0, |point| Self::current_of(circuit, point, &track.net));
            let carrying = width_for_current(amperes);
            let at = track.points.first().copied();
            if track.width < set.track {
                faults.push(Fault::new(
                    "width",
                    &track.net,
                    at,
                    format!(
                        "a track of {} is {} wide, and the thinnest the rules allow is {}",
                        track.net,
                        said(track.width),
                        said(set.track)
                    ),
                ));
            } else if track.width < carrying {
                faults.push(Fault::new(
                    "width",
                    &track.net,
                    at,
                    format!(
                        "a track of {} is {} wide and carries {} at rest, which asks {}",
                        track.net,
                        said(track.width),
                        eng(amperes, "A"),
                        said(carrying)
                    ),
                ));
            } else if let Some(wanted) = said_width.filter(|wanted| track.width < *wanted) {
                faults.push(Fault::new(
                    "width",
                    &track.net,
                    at,
                    format!(
                        "a track of {} is {} wide, and its net is to have {}",
                        track.net,
                        said(track.width),
                        said(wanted)
                    ),
                ));
            }
        }

        // Holes and the copper about them: a footprint's once, a via's
        // each.
        let mut seen = BTreeSet::new();
        for placed in &self.parts {
            let (Some(footprint), Some(key)) = (self.footprint(&placed.footprint), placed.key())
            else {
                continue;
            };
            if placed.at.is_none() || !seen.insert(footprint.name.clone()) {
                continue;
            }
            for pad in footprint.pads.iter().filter(|pad| pad.drill > 0) {
                let ring = (pad.size[0].min(pad.size[1]) - pad.drill) / 2;
                let at = placed.point(pad.at);
                if pad.drill < set.drill {
                    faults.push(Fault::new(
                        "hole",
                        &footprint.name,
                        at,
                        format!(
                            "pad {} of {} ({key}) has a hole of {}, and the smallest the rules \
                             allow is {}",
                            pad.name,
                            footprint.name,
                            said(pad.drill),
                            said(set.drill)
                        ),
                    ));
                }
                if ring < set.ring {
                    faults.push(Fault::new(
                        "ring",
                        &footprint.name,
                        at,
                        format!(
                            "pad {} of {} ({key}) has {} of copper about its hole, and the \
                             rules ask {}",
                            pad.name,
                            footprint.name,
                            said(ring),
                            said(set.ring)
                        ),
                    ));
                    break;
                }
            }
        }
        for via in &self.vias {
            if via.drill < set.drill {
                faults.push(Fault::new(
                    "hole",
                    &via.net,
                    Some(via.at),
                    format!(
                        "a via of {} has a hole of {}, and the smallest the rules allow is {}",
                        via.net,
                        said(via.drill),
                        said(set.drill)
                    ),
                ));
            }
            if (via.size - via.drill) / 2 < set.ring {
                faults.push(Fault::new(
                    "ring",
                    &via.net,
                    Some(via.at),
                    format!(
                        "a via of {} has {} of copper about its hole, and the rules ask {}",
                        via.net,
                        said((via.size - via.drill) / 2),
                        said(set.ring)
                    ),
                ));
            }
        }
        for hole in &self.holes {
            if hole.drill < set.drill {
                faults.push(Fault::new(
                    "hole",
                    "hole",
                    Some(hole.at),
                    format!(
                        "a hole of {} is smaller than the rules allow, {}",
                        said(hole.drill),
                        said(set.drill)
                    ),
                ));
            }
        }

        // Copper near the edge, or a hole with no copper.
        if self.outline.len() >= 3 {
            let shape: Vec<P> = self.outline.iter().map(|p| f(*p)).collect();
            let edge = sides(&shape);
            let mut told = BTreeSet::new();
            for (index, piece) in copper.iter().enumerate() {
                let inside = piece.core.iter().all(|p| within(*p, &shape));
                let mut least = f64::INFINITY;
                for (a, b) in &edge {
                    for (c, d) in sides(&piece.core) {
                        least = least.min(segment_segment(*a, *b, c, d));
                    }
                }
                let gap = if inside { least - piece.r } else { -1.0 };
                // What is far from the ground is kept from the edge by
                // what its voltage asks, where that is more.
                let hot = span(&piece.net)
                    .map(|span| (span, self.spacing_asked(span.from_ground())))
                    .filter(|(_, asked)| asked.distance > set.edge);
                // A track that ends on a pad of its net is where the
                // pad is, which is held to this itself: the track is
                // held where it is bare.
                let bare = || {
                    if piece.kind == Kind::Pad {
                        return Some(gap);
                    }
                    bare_gap(piece, &copper, |p| {
                        edge.iter()
                            .map(|(a, b)| point_segment(p, *a, *b))
                            .fold(f64::INFINITY, f64::min)
                    })
                };
                if let Some((span, asked)) = &hot
                    && gap >= f64::from(set.edge)
                    && gap < f64::from(asked.distance)
                    && let Some(gap) = bare().filter(|gap| *gap < f64::from(asked.distance))
                    && told.insert(ident(index))
                {
                    faults.push(Fault::new(
                        "creepage",
                        piece.net.clone().unwrap_or_else(|| piece.name.clone()),
                        Some(piece.at),
                        format!(
                            "{} is {} from the board's edge ({}), which asks {} to the edge",
                            piece.name,
                            said(gap.floor() as i32),
                            span.said(piece.net.as_deref().unwrap_or_default()),
                            asked.said
                        ),
                    ));
                    continue;
                }
                if gap < f64::from(set.edge) && told.insert(ident(index)) {
                    faults.push(Fault::new(
                        "edge",
                        piece.net.clone().unwrap_or_else(|| piece.name.clone()),
                        Some(piece.at),
                        if gap < 0.0 {
                            format!("{} reaches over the board's edge", piece.name)
                        } else {
                            format!(
                                "{} is {} from the board's edge, and the rules ask {}",
                                piece.name,
                                said(gap.floor() as i32),
                                said(set.edge)
                            )
                        },
                    ));
                }
            }
            for hole in &self.holes {
                // A screw in it, with its head or the standoff under
                // it, is taken to fill the hole and what it keeps
                // clear, at the ground's: what is far from the ground
                // is kept from that by what its voltage asks.
                let mut told = BTreeSet::new();
                for piece in &copper {
                    let gap = piece.away(f(hole.at)) - f64::from(hole.drill) / 2.0;
                    let Some((span, asked)) = span(&piece.net)
                        .map(|span| (span, self.spacing_asked(span.from_ground())))
                        .filter(|(_, asked)| asked.distance > 0)
                    else {
                        continue;
                    };
                    let taken = f64::from(hole.drill) / 2.0 + f64::from(hole.clear);
                    let middle = f(hole.at);
                    if gap >= f64::from(hole.keeps(set.clearance))
                        && gap - f64::from(hole.clear) < f64::from(asked.distance)
                        && let Some(from) = if piece.kind == Kind::Pad {
                            Some(gap - f64::from(hole.clear))
                        } else {
                            bare_gap(piece, &copper, |p| {
                                (p[0] - middle[0]).hypot(p[1] - middle[1]) - taken
                            })
                        }
                        .filter(|from| *from < f64::from(asked.distance))
                        && told.insert(piece.net.clone())
                    {
                        faults.push(Fault::new(
                            "creepage",
                            piece.net.clone().unwrap_or_else(|| piece.name.clone()),
                            Some(hole.at),
                            format!(
                                "{} is {} from {} ({}), which asks {} to a screw",
                                piece.name,
                                said(from.max(0.0).floor() as i32),
                                if hole.clear > 0 {
                                    "what a hole keeps clear"
                                } else {
                                    "a hole"
                                },
                                span.said(piece.net.as_deref().unwrap_or_default()),
                                asked.said
                            ),
                        ));
                    }
                }
                for piece in &copper {
                    let gap = piece.away(f(hole.at)) - f64::from(hole.drill) / 2.0;
                    let keeps = hole.keeps(set.clearance);
                    if gap < f64::from(keeps) {
                        faults.push(Fault::new(
                            "edge",
                            piece.net.clone().unwrap_or_else(|| piece.name.clone()),
                            Some(hole.at),
                            if keeps > set.clearance {
                                format!(
                                    "{} is {} from a hole that keeps {} about it clear",
                                    piece.name,
                                    said(gap.max(0.0).floor() as i32),
                                    said(keeps)
                                )
                            } else {
                                format!(
                                    "{} is {} from a hole, and the rules ask {}",
                                    piece.name,
                                    said(gap.max(0.0).floor() as i32),
                                    said(set.clearance)
                                )
                            },
                        ));
                        break;
                    }
                }
            }
        }

        // A track or a via in an area that is kept free. A pad there is
        // its part's, which what is left says; a pour may lie under
        // what the area is kept free for.
        for keepout in &self.keepouts {
            let [l, t, r, b] = keepout.area.map(f64::from);
            let area = [[l, t], [r, t], [r, b], [l, b]];
            let mut told = BTreeSet::new();
            for piece in copper.iter().filter(|piece| piece.kind != Kind::Pad) {
                let mut least = f64::INFINITY;
                for (a, b) in sides(&area) {
                    for (c, d) in sides(&piece.core) {
                        least = least.min(segment_segment(a, b, c, d));
                    }
                }
                let in_it = piece.core.iter().any(|p| within(*p, &area)) || least < piece.r;
                let about = piece.net.clone().unwrap_or_else(|| piece.name.clone());
                if in_it && told.insert(about.clone()) {
                    faults.push(Fault::new(
                        "keepout",
                        about,
                        // Where it is in the area if its own place is,
                        // and the area's middle if not.
                        Some(if within(f(piece.at), &area) {
                            piece.at
                        } else {
                            [
                                (keepout.area[0] + keepout.area[2]) / 2,
                                (keepout.area[1] + keepout.area[3]) / 2,
                            ]
                        }),
                        format!(
                            "{} is in {}, which is kept free{}",
                            piece.name,
                            keepout.name,
                            if keepout.why.is_empty() {
                                String::new()
                            } else {
                                format!(" ({})", keepout.why)
                            }
                        ),
                    ));
                }
            }
        }

        // Copper near a part's own metal that is no pad of a net: the
        // screw in a mounting hole, a metal body, a lug. It is at the
        // chassis's, or on the net the board says, and what is far from
        // that is kept from it by what the voltage between them asks.
        {
            let owners: Vec<String> = self
                .pads(circuit, catalogue)
                .into_iter()
                .map(|pad| pad.of)
                .collect();
            let mut told = BTreeSet::new();
            for hardware in self.hardware(circuit, catalogue, &copper) {
                let Some(its) = self.hardware_span(circuit, point, &hardware) else {
                    continue;
                };
                for (index, piece) in copper.iter().enumerate() {
                    if piece.layers & hardware.shape.layers == 0
                        || piece.net.is_none()
                        || piece.net == hardware.net
                        || (piece.kind == Kind::Pad && owners.get(index) == Some(&hardware.owner))
                    {
                        continue;
                    }
                    let Some(span) = span(&piece.net) else {
                        continue;
                    };
                    let asked = self.spacing_asked(span.between(&its));
                    if asked.distance <= 0 || hardware.stands >= asked.distance {
                        continue;
                    }
                    let whole = piece.gap(&hardware.shape);
                    if whole >= f64::from(asked.distance) {
                        continue;
                    }
                    let gap = if piece.kind == Kind::Pad {
                        Some(whole)
                    } else {
                        bare_gap(piece, &copper, |p| hardware.shape.away(p))
                    };
                    let Some(gap) = gap.filter(|gap| *gap < f64::from(asked.distance)) else {
                        continue;
                    };
                    if !told.insert((hardware.owner.clone(), hardware.what, piece.net.clone())) {
                        continue;
                    }
                    let net = piece.net.as_deref().unwrap_or_default();
                    faults.push(Fault::new(
                        "creepage",
                        net.to_owned(),
                        Some(piece.at),
                        format!(
                            "{} is {} from {} of {} ({}; the metal of {} is {}), which asks {} \
                             to it",
                            piece.name,
                            said(gap.max(0.0).floor() as i32),
                            hardware.what,
                            hardware.owner,
                            span.said(net),
                            hardware.owner,
                            match &hardware.net {
                                Some(on) => format!("on {}", its.said(on)),
                                None => "taken to be on the chassis, at the ground's".to_owned(),
                            },
                            asked.said
                        ),
                    ));
                }
            }
        }

        // A pour as it is made. The connections take a pour as whole:
        // it joins whatever of its net lies in it. Held back from
        // everything else it may not reach a pad, or be in pieces, and
        // what then hangs on the pour alone is open.
        if let Some(poured) = self.poured(circuit, catalogue, point) {
            let pads = self.pads(circuit, catalogue);
            let whole = self.pieces(&pads);
            for (net, made) in self.pieces_as(&pads, Some(&poured)) {
                let zones: Vec<usize> = (0..self.zones.len())
                    .filter(|index| self.zones[*index].net == net)
                    .collect();
                if zones.is_empty() || self.is_off(OffKey::Net(&net)) {
                    continue;
                }
                for group in whole.get(&net).into_iter().flatten() {
                    // What the whole pour joins, and the pour as made
                    // leaves in more than one piece: the largest is the
                    // rest, and each other is cut off from it.
                    let mut parts: Vec<&Vec<usize>> = made
                        .iter()
                        .filter(|part| group.contains(&part[0]))
                        .collect();
                    if parts.len() < 2 {
                        continue;
                    }
                    parts.sort_by_key(|part| std::cmp::Reverse(part.len()));
                    for cut in &parts[1..] {
                        let reached = cut.iter().any(|pad| {
                            zones
                                .iter()
                                .any(|zone| !pads[*pad].poured_at(&poured, *zone).is_empty())
                        });
                        let names: Vec<String> = cut.iter().map(|pad| pads[*pad].name()).collect();
                        let (them, is) = if names.len() == 1 {
                            ("it", "is")
                        } else {
                            ("them", "are")
                        };
                        faults.push(Fault::new(
                            "pour",
                            &net,
                            Some(pads[cut[0]].at),
                            format!(
                                "the pour of {net} does not join {} to the rest of {net} as it \
                                 is made, held back from other copper, the edge, holes and \
                                 keep-outs (by the rules, and by voltage where that is known \
                                 and asks more): {}. Lay a track to {them}, or make room for \
                                 the pour",
                                names.join(", "),
                                if reached {
                                    format!(
                                        "the copper of it that {them} {is} on is an island, \
                                         with no neck to the rest as wide as the least track, {}",
                                        said(self.rules.set().track)
                                    )
                                } else {
                                    format!("none of its copper reaches {them}")
                                }
                            ),
                        ));
                    }
                }
            }
        }

        // Things in each other's room.
        let rooms = self.rooms();
        for (index, room) in rooms.iter().enumerate() {
            for other in &rooms[index + 1..] {
                if room.clashes(other, 0) {
                    let [l, t, r, b] = room.yard;
                    faults.push(Fault::new(
                        "courtyard",
                        &room.name,
                        Some([(l + r) / 2, (t + b) / 2]),
                        format!("{} and {} take the same room", room.name, other.name),
                    ));
                }
            }
        }

        // A footprint that was the usual for want of a rating and of a
        // run, where the run now asks more of the part than that usual
        // takes.
        if let Some(point) = point {
            for device in devices(circuit) {
                let Some(placed) = self.placed(Key::Part(&device.reference)) else {
                    continue;
                };
                let (Some((blind, By::Usual(takes, unit))), Some((seen, By::Run(needs, _)))) = (
                    device.chosen(circuit, catalogue, None),
                    device.chosen(circuit, catalogue, Some(point)),
                ) else {
                    continue;
                };
                if placed.footprint == blind && seen != blind && needs > takes {
                    faults.push(Fault::new(
                        "rating",
                        &device.reference,
                        placed.at,
                        format!(
                            "{} has the footprint {blind}, the usual for {}, and the run at \
                             rest asks {} of it: the usual for that is {seen}",
                            device.reference,
                            eng(takes, unit),
                            eng(needs, unit)
                        ),
                    ));
                }
            }
        }

        // A footprint smaller than the body its part's record states:
        // one given by hand, or the largest of its kind where the body
        // is larger than any here.
        for device in devices(circuit) {
            let Some(placed) = self.placed(Key::Part(&device.reference)) else {
                continue;
            };
            let Some(part) = device.part(catalogue) else {
                continue;
            };
            let (Some(package), Some(footprint)) = (
                part.params.get("package"),
                self.footprint(&placed.footprint),
            ) else {
                continue;
            };
            // Pads for its wires: the part is not on the board.
            if on_wires(&footprint.name) {
                continue;
            }
            let Some(smaller) = smaller_than_body(package, footprint) else {
                continue;
            };
            let sized = |size: [f64; 2]| {
                if smaller.stands {
                    format!("a can {} mm across", size[0])
                } else {
                    format!("a body of {} by {} mm", size[0], size[1])
                }
            };
            let takes = if smaller.made_for {
                format!("which is made for {}", sized(smaller.takes))
            } else if smaller.stands {
                format!(
                    "whose courtyard has room for {} at most",
                    sized(smaller.takes)
                )
            } else {
                format!(
                    "whose courtyard is {} by {} mm",
                    smaller.takes[0], smaller.takes[1]
                )
            };
            // What the record alone would have given it, where that
            // takes the body.
            let fits = device
                .chosen(circuit, catalogue, None)
                .map(|(name, _)| name)
                .filter(|name| *name != placed.footprint)
                .filter(|name| {
                    shipped_named(name)
                        .is_some_and(|found| smaller_than_body(package, found).is_none())
                });
            faults.push(Fault::new(
                "body",
                &device.reference,
                placed.at,
                format!(
                    "{} has the footprint {}, {takes}, and its part {} states {} (`{}`): {}",
                    device.reference,
                    placed.footprint,
                    part.id,
                    sized(smaller.stated),
                    package.trim(),
                    match fits {
                        Some(name) => format!("{name} takes it"),
                        None => "no footprint that comes with the app takes it, so it needs \
                                 one of its own"
                            .to_owned(),
                    }
                ),
            ));
        }

        if self.rules.also.iter().any(|rule| rule == "star_ground") {
            faults.extend(self.star(circuit, catalogue));
        }
        faults
    }

    /// Star grounding: each stage's ground comes back to the pad of the
    /// ground's wire by a way of its own. With that pad taken away, no
    /// piece of the ground's copper may hold parts of two stages.
    fn star(&self, circuit: &Circuit, catalogue: &[Part]) -> Vec<Fault> {
        let mut faults = Vec::new();
        let all = devices(circuit);
        for net in circuit.nets.iter().filter(|net| net.class == "ground") {
            let name = &net.name;
            if let Some(zone) = self.zones.iter().find(|zone| &zone.net == name) {
                faults.push(Fault::new(
                    "star_ground",
                    name,
                    zone.outline.first().copied(),
                    format!(
                        "{name} is poured on the {}: a pour is not a star",
                        zone.layer
                    ),
                ));
                continue;
            }
            let stars: Vec<&str> = self
                .parts
                .iter()
                .filter(|placed| placed.net.as_ref() == Some(name) && placed.at.is_some())
                .filter_map(|placed| placed.pad.as_deref())
                .collect();
            let [star] = stars.as_slice() else {
                faults.push(Fault::new(
                    "star_ground",
                    name,
                    None,
                    format!(
                        "a star needs one placed pad for the wire of {name} to meet at, and \
                         there {}",
                        match stars.len() {
                            0 => "is none".to_owned(),
                            count => format!("are {count}"),
                        }
                    ),
                ));
                continue;
            };
            let star_name = Key::Pad(star).to_string();
            let pads: Vec<_> = self
                .pads(circuit, catalogue)
                .into_iter()
                .filter(|pad| pad.net.as_ref() == Some(name) && pad.of != star_name)
                .collect();
            let stage_of = |of: &str| -> Option<&str> {
                all.iter()
                    .find(|device| device.reference == of)
                    .and_then(|device| device.components[0].stage.as_deref())
            };
            for piece in self.pieces(&pads).remove(name).unwrap_or_default() {
                let mut stages: BTreeMap<&str, usize> = BTreeMap::new();
                for &pad in &piece {
                    if let Some(stage) = stage_of(&pads[pad].of) {
                        stages.entry(stage).or_insert(pad);
                    }
                }
                if stages.len() > 1 {
                    let names: Vec<&str> = stages.keys().copied().collect();
                    let first = *stages.values().next().expect("more than one");
                    faults.push(Fault::new(
                        "star_ground",
                        name,
                        Some(pads[first].at),
                        format!(
                            "the stages {} share one way back to {star_name} on {name}; in a \
                             star each has its own, from {}",
                            names.join(" and "),
                            pads[first].name()
                        ),
                    ));
                }
            }
        }
        faults
    }
}

/// Faults as lines, for a command and a tool.
pub fn faults_text(faults: &[Fault]) -> String {
    if faults.is_empty() {
        return "the board passes its rules\n".to_owned();
    }
    let mut text = format!(
        "{} thing{} against the rules:\n",
        faults.len(),
        if faults.len() == 1 { " is" } else { "s are" }
    );
    for fault in faults {
        text.push_str(&format!("  {}: {}\n", fault.rule, fault.text));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_current_asks_the_width_the_formula_gives() {
        // 1 A for a rise of 10 °C on 35 µm of outer copper: the figure
        // every table gives is 0.3 mm (11.8 mil).
        assert_eq!(width_for_current(1.0), 301);
        // Twice the current asks 2^(1/0.725) times the copper.
        let ratio = f64::from(width_for_current(2.0)) / f64::from(width_for_current(1.0));
        assert!((ratio - 2f64.powf(1.0 / 0.725)).abs() < 0.01, "{ratio}");
        assert_eq!(width_for_current(0.0), 0);
        assert_eq!(width_for_current(f64::NAN), 0);
    }

    #[test]
    fn a_voltage_asks_its_spacing() {
        assert_eq!(spacing_for_voltage(9.0), 100);
        assert_eq!(spacing_for_voltage(48.0), 600);
        assert_eq!(spacing_for_voltage(-250.0), 1_250);
        assert_eq!(spacing_for_voltage(450.0), 2_500);
        assert_eq!(spacing_for_voltage(600.0), 3_000);
    }

    #[test]
    fn copper_is_measured_shape_against_shape() {
        let piece = |core: Vec<P>, r: f64| Copper {
            kind: Kind::Track,
            net: None,
            of: 0,
            layers: 1,
            core,
            r,
            name: String::new(),
            at: [0, 0],
        };
        let round = piece(vec![[0.0, 0.0]], 800.0);
        let track = piece(vec![[2000.0, -5000.0], [2000.0, 5000.0]], 150.0);
        assert!((round.gap(&track) - 1050.0).abs() < 1e-6);
        let square = piece(
            vec![
                [-800.0, -800.0],
                [800.0, -800.0],
                [800.0, 800.0],
                [-800.0, 800.0],
            ],
            0.0,
        );
        assert!((square.gap(&track) - 1050.0).abs() < 1e-6);
        // A track across a square pad touches it, and one that ends in
        // it too.
        let across = piece(vec![[-3000.0, 0.0], [3000.0, 0.0]], 150.0);
        assert!(square.gap(&across) <= 0.0);
        let into = piece(vec![[0.0, 0.0], [0.0, 300.0]], 150.0);
        assert!(square.gap(&into) <= 0.0);
        assert!((square.away([1800.0, 0.0]) - 1000.0).abs() < 1e-6);
        // Every set has a name of its own and figures no smaller than
        // nothing; the default is no finer than any maker's.
        let sets = rule_sets();
        for set in sets {
            assert_eq!(rule_set_named(&set.name.to_uppercase()), Some(set));
            assert!(set.via[1] - set.via[0] >= 2 * set.ring, "{}", set.name);
            assert!(set.signal >= set.track && set.power >= set.signal);
            for (ours, theirs) in [
                (sets[0].clearance, set.clearance),
                (sets[0].track, set.track),
                (sets[0].drill, set.drill),
                (sets[0].ring, set.ring),
                (sets[0].edge, set.edge),
            ] {
                assert!(ours >= theirs, "{}", set.name);
            }
        }
    }
}
