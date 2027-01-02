//! Where a board and its circuit disagree: what is left to do.
//!
//! The circuit says which parts there are and what is connected; the
//! board says where they are and what copper joins them. Everything here
//! is worked out from the two each time, so a change to the circuit shows
//! as work on the board and never as a silent difference.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::footprint::{By, Section, Seen, Wanted, chosen, pads_of};
use super::pour::Poured;
use super::{Board, Footprint, Key, OffKey, Placed, Point, said};
use crate::bom::NOT_PARTS;
use crate::circuit::{Circuit, Component, natural_order, split_reference};
use crate::parts::{self, Part};
use crate::results::OperatingPoint;

/// The components of a circuit that are in one case: `U1a` and `U1b` are
/// the device `U1`.
#[derive(Debug, Clone)]
pub struct Device<'a> {
    pub reference: String,
    pub components: Vec<&'a Component>,
}

/// The devices of a circuit that are parts of a board, in the order a
/// person would list them.
pub fn devices(circuit: &Circuit) -> Vec<Device<'_>> {
    let mut found: Vec<Device<'_>> = Vec::new();
    for component in &circuit.components {
        if NOT_PARTS.contains(&component.kind.as_str()) {
            continue;
        }
        let reference = split_reference(&component.reference)
            .map_or(component.reference.as_str(), |(device, _)| device);
        match found
            .iter_mut()
            .find(|device| device.reference == reference)
        {
            Some(device) => device.components.push(component),
            None => found.push(Device {
                reference: reference.to_owned(),
                components: vec![component],
            }),
        }
    }
    found.sort_by(|a, b| natural_order(&a.reference, &b.reference));
    for device in &mut found {
        device
            .components
            .sort_by(|a, b| natural_order(&a.reference, &b.reference));
    }
    found
}

impl<'a> Device<'a> {
    pub fn kind(&self) -> &'a str {
        &self.components[0].kind
    }

    /// The record of the part it names, if the catalogue has it.
    pub fn part<'p>(&self, catalogue: &'p [Part]) -> Option<&'p Part> {
        let named = self
            .components
            .iter()
            .find_map(|component| component.part.as_deref())?;
        let key = parts::key(named);
        catalogue.iter().find(|part| parts::key(&part.id) == key)
    }

    fn sections(&self) -> Vec<Section<'a>> {
        self.components
            .iter()
            .map(|component| Section {
                reference: &component.reference,
                letter: split_reference(&component.reference).and_then(|(_, letter)| letter),
                kind: &component.kind,
                pins: component.pins.keys().map(String::as_str).collect(),
            })
            .collect()
    }

    /// The footprint it gets when nothing says which.
    pub fn usual(&self, circuit: &Circuit, catalogue: &[Part]) -> Option<&'static str> {
        self.chosen(circuit, catalogue, None)
            .map(|(footprint, _)| footprint)
    }

    /// The footprint it gets when nothing says which, and what its size
    /// was chosen by, with the circuit's run at rest where one is
    /// given.
    pub fn chosen(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        rest: Option<&OperatingPoint>,
    ) -> Option<(&'static str, By)> {
        chosen(&Wanted {
            kind: self.kind(),
            value: self.components[0].value.as_deref(),
            part: self.part(catalogue),
            sections: self.components.len(),
            pins: self.components[0].pins.len(),
            supply: supply(circuit),
            seen: rest.map_or_else(Seen::default, |rest| self.seen(circuit, rest)),
        })
    }

    /// What a run at rest found of it: the most voltage across any of
    /// its sections, and the most any dissipates. The ground is at
    /// nothing; a pin on a net the run does not have says nothing.
    fn seen(&self, circuit: &Circuit, rest: &OperatingPoint) -> Seen {
        let mut seen = Seen::default();
        let most = |known: &mut Option<f64>, found: f64| {
            if found.is_finite() && known.is_none_or(|known| found > known) {
                *known = Some(found);
            }
        };
        for component in &self.components {
            let volts = |pin: &str| -> Option<f64> {
                let net = component.pins.get(pin)?.as_deref()?;
                Board::volts_at(circuit, rest, net)
            };
            let across = match component.kind.as_str() {
                "capacitor" => volts("1").zip(volts("2")),
                "capacitor_polarized" => volts("+").zip(volts("-")),
                _ => None,
            };
            if let Some((a, b)) = across {
                most(&mut seen.volts, (a - b).abs());
            }
            if let Some(watts) = rest
                .components
                .get(&component.reference)
                .and_then(|reading| reading.power)
            {
                most(&mut seen.watts, watts.abs());
            }
        }
        seen
    }

    /// What it is, in a few words: `R1 (resistor, 10k)`.
    pub fn said(&self) -> String {
        let first = self.components[0];
        let what = [
            Some(first.kind.as_str()),
            first.value.as_deref(),
            first.part.as_deref().or(first.model.as_deref()),
        ];
        let what: Vec<&str> = what.into_iter().flatten().collect();
        format!("{} ({})", self.reference, what.join(", "))
    }
}

/// Every net a circuit has: the ones it lists, and the ones its pins and
/// ports are on, which need no listing.
pub(super) fn nets(circuit: &Circuit) -> BTreeSet<&str> {
    circuit
        .nets
        .iter()
        .map(|net| net.name.as_str())
        .chain(
            circuit
                .components
                .iter()
                .flat_map(|component| component.pins.values().flatten().map(String::as_str)),
        )
        .chain(circuit.ports.iter().map(|port| port.net.as_str()))
        .collect()
}

/// The most voltage, either way, that the circuit's supplies give.
fn supply(circuit: &Circuit) -> f64 {
    circuit
        .ports
        .iter()
        .filter(|port| port.kind == "supply")
        .filter_map(|port| port.voltage.as_deref())
        .filter_map(|volts| crate::circuit::parse_quantity(volts, crate::circuit::Unit::Volt))
        .fold(0.0, |most, volts| most.max(volts.abs()))
}

/// One thing still to do before the board is its circuit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Left {
    /// What kind of thing: `outline`, `footprint`, `pins`, `place`,
    /// `gone`, `wire`, `unrouted`, `stray`.
    pub what: &'static str,
    /// What it is about: a part, a port, a pad or a net.
    pub about: String,
    pub text: String,
}

impl Left {
    fn new(what: &'static str, about: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            what,
            about: about.into(),
            text: text.into(),
        }
    }
}

/// A pad of something that has a place, where it is on the board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PadAt {
    /// What it belongs to: `R1`, `port in`, `pad gnd`.
    pub of: String,
    /// The pad's own name in its footprint.
    pub pad: String,
    /// The pins of the circuit that are on it: `R1.1`, `U1a.out`.
    pub pins: Vec<String>,
    /// The net those are on; none for a pad nothing is connected to.
    pub net: Option<String>,
    pub at: Point,
    pub shape: String,
    pub size: [i32; 2],
    pub drill: i32,
    /// How far it is turned, with its part.
    pub rot: u16,
    /// The side it is on; a pad with a hole is on every layer.
    pub side: String,
}

impl PadAt {
    /// As it is named in a sentence: `R1.1`, `port in`, `U1 pad 8`.
    pub fn name(&self) -> String {
        match self.pins.as_slice() {
            [pin] => pin.clone(),
            _ if self.of.contains(' ') => self.of.clone(),
            _ => format!("{} pad {}", self.of, self.pad),
        }
    }

    /// The pieces of a zone's pour, as it is made, that its copper
    /// touches.
    pub(super) fn poured_at(&self, poured: &Poured, zone: usize) -> BTreeSet<u32> {
        let reach = f64::from(self.size[0]).hypot(f64::from(self.size[1])) / 2.0;
        let (x, y) = (f64::from(self.at[0]), f64::from(self.at[1]));
        poured.touched(zone, [x - reach, y - reach, x + reach, y + reach], |at| {
            self.holds([at[0].round() as i32, at[1].round() as i32])
        })
    }

    /// Whether a point is on its copper.
    fn holds(&self, point: Point) -> bool {
        let (dx, dy) = (
            f64::from(point[0] - self.at[0]),
            f64::from(point[1] - self.at[1]),
        );
        // Into the pad's own frame, turned back.
        let (sin, cos) = f64::from(self.rot).to_radians().sin_cos();
        let sin = if self.side == "back" { -sin } else { sin };
        let (x, y) = (dx * cos - dy * sin, dx * sin + dy * cos);
        let (half_x, half_y) = (f64::from(self.size[0]) / 2.0, f64::from(self.size[1]) / 2.0);
        if self.shape == "round" {
            x.hypot(y) <= half_x.min(half_y) + 0.5
        } else {
            x.abs() <= half_x + 0.5 && y.abs() <= half_y + 0.5
        }
    }

    fn on(&self, layer: &str) -> bool {
        self.drill > 0 || self.side == layer
    }
}

/// A connection the circuit has and the board does not yet: from one pad
/// to another, the shortest way to join two pieces of a net.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Airwire {
    pub net: String,
    pub from: String,
    pub to: String,
    pub a: Point,
    pub b: Point,
}

/// The wire of one pin of something that is off the board: which pad of
/// the board it goes to, or why it goes to none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OffWire {
    /// What is off the board: `V1`, `port HT`.
    pub of: String,
    /// The pin: `V1a.p`, `port HT`.
    pub pin: String,
    pub net: String,
    /// The pads it can go to: `pad plate`, `port in`. One, but where
    /// the net has several pads and none is said.
    pub to: Vec<String>,
    /// `pad` (it goes to one pad), `any` (to any of several on its
    /// net), `said` (to the one that was said), `chassis` (nothing on
    /// the board is on its net), `wired` (its net is joined by wire),
    /// `none` (the board has its net and no pad for the wire), `wrong`
    /// (the pad said is not there, or not on its net).
    pub how: &'static str,
    pub text: String,
}

/// What a thing on the board is in the circuit, and the net of each of
/// its footprint's pads.
struct Known<'a> {
    placed: &'a Placed,
    name: String,
    footprint: Option<&'a Footprint>,
    /// By pad name: the pins on it and their nets.
    pads: BTreeMap<String, (Vec<String>, BTreeSet<String>)>,
    /// What is not settled about its pins, if anything.
    unsettled: Option<String>,
    /// Whether the circuit has it.
    there: bool,
}

fn distance(a: Point, b: Point) -> f64 {
    f64::from(a[0] - b[0]).hypot(f64::from(a[1] - b[1]))
}

/// How far a point is from a stretch of track.
fn from_segment(point: Point, a: Point, b: Point) -> f64 {
    let (px, py) = (f64::from(point[0]), f64::from(point[1]));
    let (ax, ay) = (f64::from(a[0]), f64::from(a[1]));
    let (bx, by) = (f64::from(b[0]), f64::from(b[1]));
    let (dx, dy) = (bx - ax, by - ay);
    let length = dx * dx + dy * dy;
    let along = if length == 0.0 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / length).clamp(0.0, 1.0)
    };
    (px - (ax + along * dx)).hypot(py - (ay + along * dy))
}

/// Whether two stretches cross.
fn cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let turn = |p: Point, q: Point, r: Point| {
        let value = i64::from(q[0] - p[0]) * i64::from(r[1] - p[1])
            - i64::from(q[1] - p[1]) * i64::from(r[0] - p[0]);
        value.signum()
    };
    turn(a, b, c) * turn(a, b, d) < 0 && turn(c, d, a) * turn(c, d, b) < 0
}

/// How far apart two stretches are at their nearest.
fn between(a: Point, b: Point, c: Point, d: Point) -> f64 {
    if cross(a, b, c, d) {
        return 0.0;
    }
    from_segment(a, c, d)
        .min(from_segment(b, c, d))
        .min(from_segment(c, a, b))
        .min(from_segment(d, a, b))
}

/// Whether a point is inside a closed shape.
pub(super) fn inside(point: Point, shape: &[Point]) -> bool {
    let (x, y) = (f64::from(point[0]), f64::from(point[1]));
    let mut inside = false;
    for (index, a) in shape.iter().enumerate() {
        let b = shape[(index + 1) % shape.len()];
        let (ax, ay, bx, by) = (
            f64::from(a[0]),
            f64::from(a[1]),
            f64::from(b[0]),
            f64::from(b[1]),
        );
        if (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
            inside = !inside;
        }
    }
    inside
}

/// Sets that are joined as their members are found to touch.
struct Joined(Vec<usize>);

impl Joined {
    fn new(count: usize) -> Self {
        Self((0..count).collect())
    }

    fn find(&mut self, mut item: usize) -> usize {
        while self.0[item] != item {
            self.0[item] = self.0[self.0[item]];
            item = self.0[item];
        }
        item
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b)] = a.min(b);
    }
}

impl Board {
    fn known<'a>(&'a self, circuit: &'a Circuit, catalogue: &[Part]) -> Vec<Known<'a>> {
        let devices = devices(circuit);
        self.parts
            .iter()
            .filter_map(|placed| {
                let key = placed.key()?;
                let footprint = self.footprint(&placed.footprint);
                let mut known = Known {
                    placed,
                    name: key.to_string(),
                    footprint,
                    pads: BTreeMap::new(),
                    unsettled: None,
                    there: false,
                };
                let mut put = |pad: &str, pin: String, net: Option<&str>| {
                    let entry = known.pads.entry(pad.to_owned()).or_default();
                    entry.0.push(pin);
                    entry.1.extend(net.map(str::to_owned));
                };
                match key {
                    Key::Part(reference) => {
                        let device = devices.iter().find(|device| device.reference == reference);
                        if let (Some(device), Some(footprint)) = (device, footprint) {
                            match pads_of(&device.sections(), footprint, device.part(catalogue)) {
                                Ok(pins) => {
                                    for component in &device.components {
                                        for (pin, net) in &component.pins {
                                            let on =
                                                &pins[&(component.reference.clone(), pin.clone())];
                                            for pad in on {
                                                put(
                                                    pad,
                                                    format!("{}.{pin}", component.reference),
                                                    net.as_deref(),
                                                );
                                            }
                                        }
                                    }
                                }
                                Err(why) => known.unsettled = Some(why),
                            }
                        }
                        known.there = device.is_some();
                    }
                    Key::Port(name) => {
                        let port = circuit.ports.iter().find(|port| port.name == name);
                        if let (Some(port), Some(footprint)) = (port, footprint) {
                            for pad in footprint.pad_names() {
                                put(pad, format!("port {name}"), Some(&port.net));
                            }
                        }
                        known.there = port.is_some();
                    }
                    Key::Pad(name) => {
                        let net = placed.net.as_deref().unwrap_or_default();
                        if let Some(footprint) = footprint {
                            for pad in footprint.pad_names() {
                                put(pad, format!("pad {name}"), Some(net));
                            }
                        }
                        known.there = nets(circuit).contains(net);
                    }
                }
                Some(known)
            })
            .collect()
    }

    /// Every pad of what has a place, where it is and what is on it.
    pub fn pads(&self, circuit: &Circuit, catalogue: &[Part]) -> Vec<PadAt> {
        let mut pads = Vec::new();
        for known in self.known(circuit, catalogue) {
            let Some(footprint) = known.footprint else {
                continue;
            };
            for pad in &footprint.pads {
                let Some(at) = known.placed.point(pad.at) else {
                    continue;
                };
                let (pins, nets) = known.pads.get(&pad.name).cloned().unwrap_or_default();
                pads.push(PadAt {
                    of: known.name.clone(),
                    pad: pad.name.clone(),
                    pins,
                    // Pins of two nets on one pad are said in `left`, and
                    // the pad is on neither until that is settled.
                    net: (nets.len() == 1).then(|| nets.into_iter().next()).flatten(),
                    at,
                    shape: pad.shape.clone(),
                    size: pad.size,
                    drill: pad.drill,
                    rot: known.placed.rot,
                    side: known.placed.side.clone(),
                });
            }
        }
        pads
    }

    /// The pads of each net, and which of them the copper joins: for
    /// each net, its pads' places in `pads` by piece.
    pub(super) fn pieces(&self, pads: &[PadAt]) -> BTreeMap<String, Vec<Vec<usize>>> {
        self.pieces_as(pads, None)
    }

    /// The same, with the pours as they are made where that is given: a
    /// pour then joins only the copper of its net that a piece of it
    /// touches, and each of its pieces joins its own.
    pub(super) fn pieces_as(
        &self,
        pads: &[PadAt],
        poured: Option<&Poured>,
    ) -> BTreeMap<String, Vec<Vec<usize>>> {
        if let Some(strips) = &self.strips {
            return self.strip_pieces(strips, pads);
        }
        let mut nets: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (index, pad) in pads.iter().enumerate() {
            if let Some(net) = &pad.net {
                nets.entry(net).or_default().push(index);
            }
        }
        let layers = self.layer_names();
        let mut found = BTreeMap::new();
        for (net, of_net) in nets {
            let tracks: Vec<_> = self
                .tracks
                .iter()
                .filter(|track| track.net == net)
                .collect();
            let vias: Vec<_> = self.vias.iter().filter(|via| via.net == net).collect();
            let zones: Vec<_> = self
                .zones
                .iter()
                .enumerate()
                .filter(|(_, zone)| zone.net == net)
                .collect();
            // The pads, then the tracks, then the vias, then the zones.
            let (first_track, first_via, first_zone) = (
                of_net.len(),
                of_net.len() + tracks.len(),
                of_net.len() + tracks.len() + vias.len(),
            );
            // Where the pours are given as made, each piece of one is a
            // thing of its own, after the zones.
            let mut first_piece = Vec::new();
            let mut things = first_zone + zones.len();
            if let Some(poured) = poured {
                for (index, _) in &zones {
                    first_piece.push(things);
                    things += poured.pieces_of(*index);
                }
            }
            let mut joined = Joined::new(things);
            for (t, track) in tracks.iter().enumerate() {
                let reach = f64::from(track.width) / 2.0;
                let stretches = || track.points.windows(2).map(|pair| (pair[0], pair[1]));
                for (p, &pad) in of_net.iter().enumerate() {
                    let pad = &pads[pad];
                    if pad.on(&track.layer)
                        && (track.points.iter().any(|&point| pad.holds(point))
                            || stretches().any(|(a, b)| from_segment(pad.at, a, b) <= reach))
                    {
                        joined.join(p, first_track + t);
                    }
                }
                for (other, second) in tracks.iter().enumerate().skip(t + 1) {
                    let reach = reach + f64::from(second.width) / 2.0;
                    if second.layer == track.layer
                        && stretches().any(|(a, b)| {
                            second
                                .points
                                .windows(2)
                                .any(|pair| between(a, b, pair[0], pair[1]) <= reach)
                        })
                    {
                        joined.join(first_track + t, first_track + other);
                    }
                }
                for (v, via) in vias.iter().enumerate() {
                    let reach = reach + f64::from(via.size) / 2.0;
                    if stretches().any(|(a, b)| from_segment(via.at, a, b) <= reach) {
                        joined.join(first_track + t, first_via + v);
                    }
                }
            }
            for (v, via) in vias.iter().enumerate() {
                for (p, &pad) in of_net.iter().enumerate() {
                    if pads[pad].holds(via.at) {
                        joined.join(p, first_via + v);
                    }
                }
            }
            // A zone joins whatever of its net lies in it, on its layer.
            for (z, (index, zone)) in zones.iter().enumerate() {
                if !layers.contains(&zone.layer) {
                    continue;
                }
                if let Some(poured) = poured {
                    // The pieces of this zone, numbered as they come.
                    let mut numbered: BTreeMap<u32, usize> = BTreeMap::new();
                    let mut thing = |piece: u32| {
                        let next = first_piece[z] + numbered.len();
                        *numbered.entry(piece).or_insert(next)
                    };
                    let whole = |p: [f64; 2]| [p[0].round() as i32, p[1].round() as i32];
                    for (p, &pad) in of_net.iter().enumerate() {
                        let pad = &pads[pad];
                        if !pad.on(&zone.layer) {
                            continue;
                        }
                        for piece in pad.poured_at(poured, *index) {
                            joined.join(p, thing(piece));
                        }
                    }
                    for (t, track) in tracks.iter().enumerate() {
                        if track.layer != zone.layer {
                            continue;
                        }
                        let reach = f64::from(track.width) / 2.0;
                        for pair in track.points.windows(2) {
                            let bounds = [
                                f64::from(pair[0][0].min(pair[1][0])) - reach,
                                f64::from(pair[0][1].min(pair[1][1])) - reach,
                                f64::from(pair[0][0].max(pair[1][0])) + reach,
                                f64::from(pair[0][1].max(pair[1][1])) + reach,
                            ];
                            for piece in poured.touched(*index, bounds, |at| {
                                from_segment(whole(at), pair[0], pair[1]) <= reach
                            }) {
                                joined.join(first_track + t, thing(piece));
                            }
                        }
                    }
                    for (v, via) in vias.iter().enumerate() {
                        let reach = f64::from(via.size) / 2.0;
                        let (x, y) = (f64::from(via.at[0]), f64::from(via.at[1]));
                        for piece in poured.touched(
                            *index,
                            [x - reach, y - reach, x + reach, y + reach],
                            |at| (at[0] - x).hypot(at[1] - y) <= reach,
                        ) {
                            joined.join(first_via + v, thing(piece));
                        }
                    }
                    continue;
                }
                for (p, &pad) in of_net.iter().enumerate() {
                    if pads[pad].on(&zone.layer) && inside(pads[pad].at, &zone.outline) {
                        joined.join(p, first_zone + z);
                    }
                }
                for (t, track) in tracks.iter().enumerate() {
                    if track.layer == zone.layer
                        && track
                            .points
                            .iter()
                            .any(|&point| inside(point, &zone.outline))
                    {
                        joined.join(first_track + t, first_zone + z);
                    }
                }
                for (v, via) in vias.iter().enumerate() {
                    if inside(via.at, &zone.outline) {
                        joined.join(first_via + v, first_zone + z);
                    }
                }
            }
            let mut pieces: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for (p, &pad) in of_net.iter().enumerate() {
                pieces.entry(joined.find(p)).or_default().push(pad);
            }
            found.insert(net.to_owned(), pieces.into_values().collect());
        }
        found
    }

    /// The connections still to make between things that have a place:
    /// for each net in more than one piece, the shortest lines that would
    /// make it one.
    pub fn airwires(&self, circuit: &Circuit, catalogue: &[Part]) -> Vec<Airwire> {
        let pads = self.pads(circuit, catalogue);
        let mut wires = Vec::new();
        for (net, mut pieces) in self.pieces(&pads) {
            // A net that is joined by wire, off the board, asks no copper.
            if self.is_off(OffKey::Net(&net)) {
                continue;
            }
            // Join the piece nearest to the first until one is left.
            let mut grown = pieces.remove(0);
            while !pieces.is_empty() {
                let mut best: Option<(f64, usize, usize, usize)> = None;
                for (piece, members) in pieces.iter().enumerate() {
                    for &b in members {
                        for &a in &grown {
                            let apart = distance(pads[a].at, pads[b].at);
                            if best.is_none_or(|(least, ..)| apart < least) {
                                best = Some((apart, piece, a, b));
                            }
                        }
                    }
                }
                let (_, piece, a, b) = best.expect("a piece has a pad");
                wires.push(Airwire {
                    net: net.clone(),
                    from: pads[a].name(),
                    to: pads[b].name(),
                    a: pads[a].at,
                    b: pads[b].at,
                });
                grown.extend(pieces.remove(piece));
            }
        }
        wires
    }

    /// Where the wire of each pin of what is off the board goes: the pad
    /// of the board on the pin's net, the one said where there are
    /// several, or none where nothing on the board is on that net. A
    /// pin on no net has no wire.
    pub fn off_wires(&self, circuit: &Circuit) -> Vec<OffWire> {
        let all = devices(circuit);
        // What of the board is on a net: the parts and ports that are
        // not off it.
        let on_board = |net: &str| {
            all.iter().any(|device| {
                !self.is_off(OffKey::Part(&device.reference))
                    && device.components.iter().any(|component| {
                        component.pins.values().any(|on| on.as_deref() == Some(net))
                    })
            })
        };
        // The pads a wire on a net can go to: a wire's pad, and the pad
        // of a port that is on the board.
        let pads_on = |net: &str| -> Vec<String> {
            let mut found: Vec<String> = self
                .parts
                .iter()
                .filter(|placed| placed.pad.is_some() && placed.net.as_deref() == Some(net))
                .filter_map(|placed| placed.key().map(|key| key.to_string()))
                .collect();
            found.extend(
                circuit
                    .ports
                    .iter()
                    .filter(|port| port.net == net && !self.is_off(OffKey::Port(&port.name)))
                    .map(|port| Key::Port(&port.name).to_string()),
            );
            found.sort();
            found
        };
        let mut wires = Vec::new();
        let mut wire = |of: &str, pin: String, said: Option<&String>, net: &str| {
            let pads = pads_on(net);
            let (to, how, text) = if let Some(said) = said {
                // As the file names it: a pad's own name, or `port:NAME`.
                let wanted = said.strip_prefix("port:").map_or_else(
                    || Key::Pad(said).to_string(),
                    |port| Key::Port(port).to_string(),
                );
                if pads.contains(&wanted) {
                    (
                        vec![wanted.clone()],
                        "said",
                        format!("{pin} (net {net}) goes to {wanted}, as said"),
                    )
                } else {
                    let on_board = self
                        .parts
                        .iter()
                        .any(|placed| placed.key().is_some_and(|key| key.to_string() == wanted));
                    (
                        Vec::new(),
                        "wrong",
                        if on_board {
                            format!(
                                "{pin} is said to go to {wanted}, which is not on its net {net}"
                            )
                        } else {
                            format!(
                                "{pin} (net {net}) is said to go to {wanted}, which the board \
                                 has not"
                            )
                        },
                    )
                }
            } else if self.is_off(OffKey::Net(net)) {
                (
                    Vec::new(),
                    "wired",
                    format!("{pin} (net {net}) is wired off the board, as its net is"),
                )
            } else {
                match pads.as_slice() {
                    [] if on_board(net) => (
                        Vec::new(),
                        "none",
                        format!(
                            "{pin} (net {net}) has no pad on the board for its wire: `daudio \
                             board pad NAME {net}` makes one"
                        ),
                    ),
                    [] => (
                        Vec::new(),
                        "chassis",
                        format!(
                            "{pin} (net {net}) is wired off the board: nothing on the board is \
                             on {net}"
                        ),
                    ),
                    [one] => (
                        vec![one.clone()],
                        "pad",
                        format!("{pin} (net {net}) goes to {one}"),
                    ),
                    several => (
                        several.to_vec(),
                        "any",
                        format!(
                            "{pin} (net {net}) goes to any of {}: they are one net",
                            several.join(", ")
                        ),
                    ),
                }
            };
            wires.push(OffWire {
                of: of.to_owned(),
                pin,
                net: net.to_owned(),
                to,
                how,
                text,
            });
        };
        for off in &self.off {
            match off.key() {
                Some(OffKey::Part(reference)) => {
                    let Some(device) = all.iter().find(|device| device.reference == reference)
                    else {
                        continue;
                    };
                    for component in &device.components {
                        for (name, net) in &component.pins {
                            let Some(net) = net.as_deref() else { continue };
                            let pin = format!("{}.{name}", component.reference);
                            let said = off.to.get(&pin);
                            wire(reference, pin, said, net);
                        }
                    }
                }
                Some(OffKey::Port(name)) => {
                    let Some(port) = circuit.ports.iter().find(|port| port.name == name) else {
                        continue;
                    };
                    let of = OffKey::Port(name).to_string();
                    wire(&of, of.clone(), off.to.get(name), &port.net);
                }
                _ => {}
            }
        }
        wires
    }

    /// What is left to do before the board is its circuit, in the order
    /// it is done: an outline, a footprint for every part, a place for
    /// each, then the connections.
    pub fn left(&self, circuit: &Circuit, catalogue: &[Part]) -> Vec<Left> {
        let mut left = Vec::new();
        if self.outline.is_empty() {
            left.push(Left::new(
                "outline",
                "board",
                "the board has no outline: say its size",
            ));
        }
        // What the circuit has and the board does not.
        for device in devices(circuit) {
            if self.placed(Key::Part(&device.reference)).is_none()
                && !self.is_off(OffKey::Part(&device.reference))
            {
                left.push(Left::new(
                    "footprint",
                    &device.reference,
                    format!("{} has no footprint: it is not on the board", device.said()),
                ));
            }
        }
        for port in &circuit.ports {
            if self.placed(Key::Port(&port.name)).is_none()
                && !self.is_off(OffKey::Port(&port.name))
            {
                left.push(Left::new(
                    "footprint",
                    format!("port {}", port.name),
                    format!(
                        "port {} (net {}) has no pad: it is not on the board",
                        port.name, port.net
                    ),
                ));
            }
        }
        // What the board has: gone from the circuit, unsettled, or with
        // no place yet.
        let known = self.known(circuit, catalogue);
        for known in &known {
            let name = &known.name;
            if !known.there {
                let text = match known.placed.key() {
                    Some(Key::Pad(_)) => format!(
                        "{name} is on net {}, which the circuit no longer has",
                        known.placed.net.as_deref().unwrap_or_default()
                    ),
                    _ => format!("{name} is on the board, and the circuit no longer has it"),
                };
                left.push(Left::new("gone", name, text));
                continue;
            }
            if let Some(why) = &known.unsettled {
                left.push(Left::new("pins", name, why.clone()));
            }
            for (pad, (pins, nets)) in &known.pads {
                if nets.len() > 1 {
                    left.push(Left::new(
                        "pins",
                        name,
                        format!(
                            "{} are both on pad {pad} of {}, and the circuit has them on \
                             different nets ({})",
                            pins.join(" and "),
                            known.placed.footprint,
                            nets.iter().cloned().collect::<Vec<_>>().join(", ")
                        ),
                    ));
                }
            }
            if known.placed.at.is_none() {
                left.push(Left::new(
                    "place",
                    name,
                    format!("{name} ({}) has no place yet", known.placed.footprint),
                ));
            } else if let (Some(at), Some(extent)) = (known.placed.at, self.extent())
                && !(extent[0]..=extent[2]).contains(&at[0])
                    | !(extent[1]..=extent[3]).contains(&at[1])
            {
                left.push(Left::new(
                    "place",
                    name,
                    format!(
                        "{name} is at {}, {}, off the board",
                        said(at[0]).trim_end_matches(" mm"),
                        said(at[1])
                    ),
                ));
            } else if let Some(room) = known
                .footprint
                .and_then(|footprint| super::Room::of(known.placed, footprint))
            {
                // A stripboard's edge is tight about its holes, and what
                // matters there is that each lead is in one.
                if self.strips.is_none() && !self.holds(room.yard) {
                    left.push(Left::new(
                        "place",
                        name,
                        format!("{name} reaches over the board's edge"),
                    ));
                }
                if let Some(hole) = self.hole_in(room.yard) {
                    left.push(Left::new(
                        "overlap",
                        name,
                        format!(
                            "{name} is over the hole at {}, {}",
                            said(hole.at[0]).trim_end_matches(" mm"),
                            said(hole.at[1])
                        ),
                    ));
                }
                for keepout in &self.keepouts {
                    if super::room::overlap(keepout.area, room.yard) {
                        left.push(Left::new(
                            "keepout",
                            name,
                            format!(
                                "{name} is in {}, where nothing is to be placed{}",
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
        }
        // What is off the board: gone from the circuit, or a pin whose
        // wire has no pad to go to.
        let all_nets = nets(circuit);
        for off in &self.off {
            let Some(key) = off.key() else { continue };
            let there = match key {
                OffKey::Part(reference) => devices(circuit)
                    .iter()
                    .any(|device| device.reference == reference),
                OffKey::Port(name) => circuit.ports.iter().any(|port| port.name == name),
                OffKey::Net(name) => all_nets.contains(name),
            };
            if !there {
                left.push(Left::new(
                    "gone",
                    key.to_string(),
                    format!("{key} is said to be off the board, and the circuit no longer has it"),
                ));
            }
        }
        for wire in self.off_wires(circuit) {
            if matches!(wire.how, "none" | "wrong") {
                left.push(Left::new("wire", &wire.of, wire.text));
            }
        }
        // Things in each other's way.
        let rooms = self.rooms();
        for (index, room) in rooms.iter().enumerate() {
            for other in &rooms[index + 1..] {
                if room.clashes(other, 0) {
                    left.push(Left::new(
                        "overlap",
                        &room.name,
                        if room.side == other.side {
                            format!("{} and {} take the same room", room.name, other.name)
                        } else {
                            format!(
                                "{} and {} are on opposite sides, and a pad of one comes through                                  into the other",
                                room.name, other.name
                            )
                        },
                    ));
                }
            }
        }
        // The connections between what has a place.
        let pads = self.pads(circuit, catalogue);
        let wires = self.airwires(circuit, catalogue);
        for (net, pieces) in self.pieces(&pads) {
            if pieces.len() < 2 || self.is_off(OffKey::Net(&net)) {
                continue;
            }
            let of_net: Vec<String> = wires
                .iter()
                .filter(|wire| wire.net == net)
                .map(|wire| format!("{} to {}", wire.from, wire.to))
                .collect();
            let count = of_net.len();
            let shown = if count > 4 {
                format!("{} and {} more", of_net[..3].join(", "), count - 3)
            } else {
                of_net.join(", ")
            };
            left.push(Left::new(
                "unrouted",
                &net,
                format!(
                    "net {net}: {count} connection{} not routed: {shown}",
                    if count == 1 { "" } else { "s" }
                ),
            ));
        }
        // Copper on nets the circuit does not have.
        let nets = nets(circuit);
        let mut stray: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
        for track in &self.tracks {
            stray.entry(&track.net).or_default()[0] += 1;
        }
        for via in &self.vias {
            stray.entry(&via.net).or_default()[1] += 1;
        }
        for zone in &self.zones {
            stray.entry(&zone.net).or_default()[2] += 1;
        }
        for (net, counts) in stray {
            if nets.contains(net) {
                continue;
            }
            let what: Vec<String> = counts
                .iter()
                .zip(["track", "via", "zone"])
                .filter(|(count, _)| **count > 0)
                .map(|(count, word)| {
                    format!("{count} {word}{}", if *count == 1 { "" } else { "s" })
                })
                .collect();
            left.push(Left::new(
                "stray",
                net,
                format!(
                    "net {net}: {} on a net the circuit no longer has",
                    what.join(", ")
                ),
            ));
        }
        left
    }
}
