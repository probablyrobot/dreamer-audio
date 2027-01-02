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
use super::footprint::By;
use super::left::devices;
use super::{Board, Key, Point, said};
use crate::circuit::Circuit;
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
    /// `ring`, `edge`, `keepout`, `courtyard`, `rating`, `panel`,
    /// `star_ground`, `separation`.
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
        let volts = |net: &Option<String>| -> Option<f64> {
            Self::volts_at(circuit, point?, net.as_deref()?)
        };
        let separate = self.rules.also.iter().any(|rule| rule == "separation");
        let reach = f64::from(set.clearance.max(SEPARATION).max(2_500));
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
            let between = match (volts(&one.net), volts(&two.net)) {
                (Some(a), Some(b)) => (a - b).abs(),
                _ => 0.0,
            };
            let creep = if between > 30.0 {
                spacing_for_voltage(between)
            } else {
                0
            };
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
                        "{} is {} from {} with {} between them at rest, which asks {}",
                        netted(track),
                        said(gap.floor() as i32),
                        netted(other),
                        eng(between, "V"),
                        said(creep)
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
