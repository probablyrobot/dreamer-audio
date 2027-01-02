//! Routing: finding a way for copper between pads.
//!
//! A router for two layers on a grid of a fortieth of an inch, good
//! enough for a pedal or a small amplifier and no rival to a tool made
//! for it. A way is looked for from one piece of a net's copper to any
//! other, along the grid and its diagonals on the front or the back,
//! through a via where it must change sides, keeping the rule set's
//! clearance from every other net's copper, from holes and from the
//! edge. What has no way is left unrouted and said: nothing is forced,
//! and nothing already on the board is moved or taken away.
//!
//! Whether a place is free is kept on a finer grid, an eighth of a
//! millimetre, so that a track may pass between two pads a tenth of an
//! inch apart; each step of a way is tried cell by cell on it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use super::left::devices;
use super::rules::{Copper, Figure, Kind, SEPARATION, Span};
use super::{Board, Point, Track, Via, said};
use crate::circuit::Circuit;
use crate::parts::Part;
use crate::results::{OperatingPoint, eng};

/// The fine grid, and how many of its cells a step of the routing grid
/// is: 0.635 mm.
const FINE: i32 = 127;
const STEP: i32 = 5;
/// What is added to every distance kept, for the corners the fine grid
/// cuts.
const MARGIN: f64 = 12.0;
/// What a step costs straight and on the diagonal, a turn, and a change
/// of side.
const STRAIGHT: u32 = 10;
const DIAGONAL: u32 = 14;
const TURN: u32 = 4;
const THROUGH: u32 = 160;

const FREE: u16 = 0;
const NOBODY: u16 = u16::MAX;

/// The eight ways on from a point.
const WAYS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// For one half-width of copper: whose each cell of the fine grid is,
/// on the front and on the back.
struct Claims {
    half: f64,
    cells: [Vec<u16>; 2],
}

struct Router {
    /// The fine grid: its first cell and how many across and down.
    origin: [i32; 2],
    size: [i32; 2],
    clearance: f64,
    edge: f64,
    /// Which bit of a piece of copper's layers is the front, which the
    /// back.
    sides: [u8; 2],
    names: [String; 2],
    ids: BTreeMap<String, u16>,
    copper: Vec<Copper>,
    /// How far each cell is inside the board's edge; less than nothing
    /// outside.
    inside: Vec<f32>,
    claims: Vec<Claims>,
    via: [i32; 2],
    /// Pads the board's zones join, as pairs of places in `copper`.
    poured: Vec<(usize, usize)>,
    tracks: Vec<Track>,
    vias: Vec<Via>,
    /// What each net is taken to be at, as the check takes it: where
    /// it rests, as far as it swings, what the board says of it.
    volts: BTreeMap<String, Span>,
    /// The board as it was given, for what a voltage asks by its rules.
    rules: Board,
    /// The board's own holes: the middle of each, and how far from it a
    /// screw is taken to reach.
    screws: Vec<([f64; 2], f64)>,
    /// The parts' own metal that is no pad of a net.
    hardware: Vec<super::rules::Hardware>,
    /// For the net being routed: the cells of each side that are nearer
    /// another net's copper than the voltage between the two allows,
    /// where that asks more than the rule set's clearance, and nearer
    /// the edge or a screw than its own voltage allows.
    barred: Option<[Vec<bool>; 2]>,
    /// The most any net was kept from another for the voltage between
    /// them, that voltage, and whether both were taken where they rest.
    kept: Option<(i32, f64, bool)>,
    /// The most any net was kept from the edge and from a screw for its
    /// own voltage, and that voltage.
    kept_in: Option<(i32, f64)>,
    /// Whether the board asks that a supply's track and a signal's keep
    /// apart, and the class of each net that has one said.
    separate: bool,
    classes: BTreeMap<String, String>,
    /// Whether any track was kept from another for that.
    kept_apart: bool,
    /// Under `star_ground`, each ground net whose parts are of more
    /// than one stage, with the name its copper goes by for each stage:
    /// a stage's ground is joined in itself, and to nothing of another's.
    stars: BTreeMap<String, Vec<String>>,
}

/// What parts a net's name from the stage its copper is of, where a
/// star keeps the stages apart.
const OF_STAGE: char = '\u{1f}';

/// The net a piece of copper is of, whatever stage it goes by.
fn real(net: &str) -> &str {
    net.split(OF_STAGE).next().unwrap_or(net)
}

/// A ground net that a star keeps in stages: what is joined and what is
/// left for the hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Starred {
    pub net: String,
    pub stages: Vec<String>,
    /// The pad the ground's wire meets at, if there is one and only one.
    pub star: Option<String>,
    /// Pads of the net that are of no stage, by what they belong to.
    pub loose: Vec<String>,
}

impl Board {
    /// Under `star_ground`, the ground nets whose pads are of more than
    /// one stage: the router joins each stage's in itself and leaves
    /// the way from each to the star for the hand. With one stage or
    /// none, any way of joining the ground is a star to the check.
    pub(crate) fn starred(&self, circuit: &Circuit, pads: &[super::PadAt]) -> Vec<Starred> {
        if !self.rules.also.iter().any(|rule| rule == "star_ground") {
            return Vec::new();
        }
        let all = devices(circuit);
        let stage_of = |of: &str| -> Option<&str> {
            all.iter()
                .find(|device| device.reference == of)
                .and_then(|device| device.components[0].stage.as_deref())
        };
        let mut found = Vec::new();
        for net in circuit.nets.iter().filter(|net| net.class == "ground") {
            let on: Vec<&super::PadAt> = pads
                .iter()
                .filter(|pad| pad.net.as_ref() == Some(&net.name))
                .collect();
            let stages: BTreeSet<&str> = on.iter().filter_map(|pad| stage_of(&pad.of)).collect();
            if stages.len() < 2 {
                continue;
            }
            let stars: Vec<String> = self
                .parts
                .iter()
                .filter(|placed| placed.net.as_ref() == Some(&net.name) && placed.at.is_some())
                .filter_map(|placed| placed.pad.as_deref())
                .map(|pad| super::Key::Pad(pad).to_string())
                .collect();
            let star = match stars.as_slice() {
                [only] => Some(only.clone()),
                _ => None,
            };
            let mut loose: Vec<String> = on
                .iter()
                .filter(|pad| stage_of(&pad.of).is_none() && Some(&pad.of) != star.as_ref())
                .map(|pad| pad.of.clone())
                .collect();
            loose.dedup();
            found.push(Starred {
                net: net.name.clone(),
                stages: stages.into_iter().map(str::to_owned).collect(),
                star,
                loose,
            });
        }
        found
    }
}

/// A point of the routing grid on a side.
type Node = (usize, i32, i32);

impl Router {
    /// `staged` keeps the stages of a starred ground apart: for routing
    /// everything, not for a way between two pads that were named.
    fn new(
        board: &Board,
        circuit: &Circuit,
        catalogue: &[Part],
        rest: Option<&OperatingPoint>,
        staged: bool,
    ) -> Option<Self> {
        let [left, top, right, bottom] = board.extent()?;
        let set = board.rules.set();
        let layers = board.layer_names();
        let origin = [left.div_euclid(FINE), top.div_euclid(FINE)];
        let size = [
            right.div_euclid(FINE) - origin[0] + 2,
            bottom.div_euclid(FINE) - origin[1] + 2,
        ];
        let mut copper = board.copper(circuit, catalogue);
        let hardware = board.hardware(circuit, catalogue, &copper);
        // Holes with no copper are in every net's way.
        let hole = |at: Point, drill: i32| Copper {
            kind: Kind::Via,
            net: None,
            of: usize::MAX,
            layers: u8::MAX,
            core: vec![[f64::from(at[0]), f64::from(at[1])]],
            r: f64::from(drill) / 2.0,
            name: "a hole".to_owned(),
            at,
        };
        let pads = board.pads(circuit, catalogue);
        let mut poured = Vec::new();
        for pieces in board.pieces(&pads).into_values() {
            for piece in pieces {
                for pair in piece.windows(2) {
                    poured.push((pair[0], pair[1]));
                }
            }
        }
        // One that keeps more about it clear than the rules ask of a
        // hole is in the way as a hole that much wider.
        for known in &board.holes {
            let more = (known.keeps(set.clearance) - set.clearance).max(0);
            copper.push(hole(known.at, known.drill + 2 * more));
        }
        for placed in &board.parts {
            if let Some(footprint) = board.footprint(&placed.footprint) {
                for [x, y, drill] in &footprint.holes {
                    if let Some(at) = placed.point([*x, *y]) {
                        copper.push(hole(at, *drill));
                    }
                }
            }
        }
        // Under a star, a ground's copper goes by its stage: another
        // stage's is then another net's to every way that is looked
        // for, kept clear of and never joined.
        let mut stars: BTreeMap<String, Vec<String>> = BTreeMap::new();
        if staged {
            let all = devices(circuit);
            for starred in board.starred(circuit, &pads) {
                let named = |stage: &str| format!("{}{OF_STAGE}{stage}", starred.net);
                for (index, pad) in pads.iter().enumerate() {
                    if pad.net.as_ref() != Some(&starred.net) {
                        continue;
                    }
                    let stage = all
                        .iter()
                        .find(|device| device.reference == pad.of)
                        .and_then(|device| device.components[0].stage.as_deref());
                    // The copper of a pad is where the pad is in the
                    // list of them.
                    if let Some(piece) = copper
                        .get_mut(index)
                        .filter(|piece| piece.kind == Kind::Pad && piece.at == pad.at)
                    {
                        piece.net = Some(match stage {
                            Some(stage) => named(stage),
                            // Of no stage: its own, and left alone.
                            None => format!("{}{OF_STAGE}{OF_STAGE}{}", starred.net, pad.of),
                        });
                    }
                }
                // A track or a via that is there already is of the
                // stage of what it touches.
                loop {
                    let found = (0..copper.len()).find_map(|loose| {
                        if copper[loose].net.as_ref() != Some(&starred.net) {
                            return None;
                        }
                        copper
                            .iter()
                            .find(|known| {
                                known.net.as_deref().is_some_and(|net| {
                                    net != starred.net && real(net) == starred.net
                                }) && known.layers & copper[loose].layers != 0
                                    && known.gap(&copper[loose]) <= 0.5
                            })
                            .and_then(|known| known.net.clone())
                            .map(|net| (loose, net))
                    });
                    match found {
                        Some((loose, net)) => copper[loose].net = Some(net),
                        None => break,
                    }
                }
                stars.insert(
                    starred.net.clone(),
                    starred.stages.iter().map(|stage| named(stage)).collect(),
                );
            }
        }
        let mut ids = BTreeMap::new();
        for net in &circuit.nets {
            let next = ids.len() as u16 + 1;
            ids.entry(net.name.clone()).or_insert(next);
        }
        for piece in &copper {
            if let Some(net) = &piece.net {
                let next = ids.len() as u16 + 1;
                ids.entry(net.clone()).or_insert(next);
            }
        }
        // How far inside the edge each cell is.
        let shape: Vec<[f64; 2]> = board
            .outline
            .iter()
            .map(|p| [f64::from(p[0]), f64::from(p[1])])
            .collect();
        let mut inside = Vec::with_capacity((size[0] * size[1]) as usize);
        for j in 0..size[1] {
            for i in 0..size[0] {
                let p = [
                    f64::from((origin[0] + i) * FINE),
                    f64::from((origin[1] + j) * FINE),
                ];
                inside.push(super::rules::inside_by(p, &shape) as f32);
            }
        }
        let mut halves: BTreeSet<i32> = circuit
            .nets
            .iter()
            .map(|net| board.width_at(circuit, &net.name, rest))
            .collect();
        halves.insert(set.via[1]);
        let mut router = Self {
            origin,
            size,
            clearance: f64::from(set.clearance),
            edge: f64::from(set.edge),
            sides: [1, 1 << (layers.len() - 1)],
            names: ["front".to_owned(), "back".to_owned()],
            ids,
            copper: Vec::new(),
            inside,
            claims: halves
                .into_iter()
                .map(|width| Claims {
                    half: f64::from(width) / 2.0,
                    cells: [
                        vec![FREE; (size[0] * size[1]) as usize],
                        vec![FREE; (size[0] * size[1]) as usize],
                    ],
                })
                .collect(),
            via: set.via,
            poured,
            tracks: Vec::new(),
            vias: Vec::new(),
            volts: BTreeMap::new(),
            rules: Board {
                rules: board.rules.clone(),
                ..Board::empty()
            },
            screws: board
                .holes
                .iter()
                .map(|hole| {
                    (
                        [f64::from(hole.at[0]), f64::from(hole.at[1])],
                        f64::from(hole.drill) / 2.0 + f64::from(hole.clear),
                    )
                })
                .collect(),
            hardware,
            barred: None,
            kept: None,
            kept_in: None,
            separate: board.rules.also.iter().any(|rule| rule == "separation"),
            classes: circuit
                .nets
                .iter()
                .map(|net| (net.name.clone(), net.class.clone()))
                .collect(),
            kept_apart: false,
            stars,
        };
        let names: Vec<String> = router.ids.keys().cloned().collect();
        for net in names {
            if let Some(span) = board.span_of(circuit, rest, real(&net)) {
                router.volts.insert(net, span);
            }
        }
        for claims in &mut router.claims {
            let keep = (router.edge + claims.half) as f32;
            for (cell, inside) in router.inside.iter().enumerate() {
                if *inside < keep {
                    claims.cells[0][cell] = NOBODY;
                    claims.cells[1][cell] = NOBODY;
                }
            }
        }
        for piece in copper {
            router.lay(piece);
        }
        // An area that is kept free is nobody's: no track or via is laid
        // with any of its copper in it. What already has a net there (a
        // pad of a part that stands in it) stays that net's.
        for keepout in &board.keepouts {
            let [l, t, r, b] = keepout.area.map(f64::from);
            for claims in &mut router.claims {
                let reach = claims.half;
                let first = [
                    (((l - reach) / f64::from(FINE)).floor() as i32 - origin[0]).max(0),
                    (((t - reach) / f64::from(FINE)).floor() as i32 - origin[1]).max(0),
                ];
                let last = [
                    (((r + reach) / f64::from(FINE)).ceil() as i32 - origin[0]).min(size[0] - 1),
                    (((b + reach) / f64::from(FINE)).ceil() as i32 - origin[1]).min(size[1] - 1),
                ];
                for j in first[1]..=last[1] {
                    for i in first[0]..=last[0] {
                        let p = [
                            f64::from((origin[0] + i) * FINE),
                            f64::from((origin[1] + j) * FINE),
                        ];
                        // How far the point is from the area; nothing
                        // inside it.
                        let away = (l - p[0])
                            .max(p[0] - r)
                            .max(0.0)
                            .hypot((t - p[1]).max(p[1] - b).max(0.0));
                        if away > reach {
                            continue;
                        }
                        let cell = (j * size[0] + i) as usize;
                        for side in 0..2 {
                            if claims.cells[side][cell] == FREE {
                                claims.cells[side][cell] = NOBODY;
                            }
                        }
                    }
                }
            }
        }
        Some(router)
    }

    /// Puts a piece of copper on the board: every grid learns whose the
    /// cells about it are.
    fn lay(&mut self, piece: Copper) {
        let id = piece
            .net
            .as_ref()
            .and_then(|net| self.ids.get(net).copied())
            .unwrap_or(NOBODY);
        let bounds = piece.bounds();
        for claims in &mut self.claims {
            let reach = self.clearance + claims.half + MARGIN;
            let first = [
                (((bounds[0] - reach) / f64::from(FINE)).floor() as i32 - self.origin[0]).max(0),
                (((bounds[1] - reach) / f64::from(FINE)).floor() as i32 - self.origin[1]).max(0),
            ];
            let last = [
                (((bounds[2] + reach) / f64::from(FINE)).ceil() as i32 - self.origin[0])
                    .min(self.size[0] - 1),
                (((bounds[3] + reach) / f64::from(FINE)).ceil() as i32 - self.origin[1])
                    .min(self.size[1] - 1),
            ];
            for j in first[1]..=last[1] {
                for i in first[0]..=last[0] {
                    let p = [
                        f64::from((self.origin[0] + i) * FINE),
                        f64::from((self.origin[1] + j) * FINE),
                    ];
                    if piece.away(p) >= reach {
                        continue;
                    }
                    let cell = (j * self.size[0] + i) as usize;
                    for side in 0..2 {
                        if piece.layers & self.sides[side] != 0 {
                            let known = &mut claims.cells[side][cell];
                            *known = if *known == FREE || *known == id {
                                id
                            } else {
                                NOBODY
                            };
                        }
                    }
                }
            }
        }
        self.copper.push(piece);
    }

    /// The claims for a width of copper.
    fn claims_for(&self, width: i32) -> usize {
        self.claims
            .iter()
            .position(|claims| claims.half >= f64::from(width) / 2.0)
            .unwrap_or(self.claims.len() - 1)
    }

    /// Where a point of the routing grid is on the board.
    fn at(&self, node: Node) -> Point {
        [node.1 * STEP * FINE, node.2 * STEP * FINE]
    }

    /// Whether a cell of the fine grid, by its place on the board in
    /// cells, is free for a net.
    fn free(&self, claims: usize, side: usize, i: i32, j: i32, id: u16) -> bool {
        let (i, j) = (i - self.origin[0], j - self.origin[1]);
        if i < 0 || j < 0 || i >= self.size[0] || j >= self.size[1] {
            return false;
        }
        let cell = (j * self.size[0] + i) as usize;
        if self
            .barred
            .as_ref()
            .is_some_and(|barred| barred[side][cell])
        {
            return false;
        }
        let known = self.claims[claims].cells[side][cell];
        known == FREE || known == id
    }

    /// The class of a net: a signal unless the circuit says otherwise.
    fn class(&self, net: &str) -> &str {
        self.classes.get(real(net)).map_or("signal", String::as_str)
    }

    /// Under `separation`, bars a supply's track from where it would
    /// run nearer a signal's track than the rule asks, and a signal's
    /// from a supply's: as the check holds the two, track to track.
    /// Whether anything was barred.
    fn bar_apart(&mut self, net: &str, width: i32, barred: &mut [Vec<bool>; 2]) -> bool {
        if !self.separate {
            return false;
        }
        let other = match self.class(net) {
            "supply" => "signal",
            "signal" => "supply",
            _ => return false,
        };
        let reach = f64::from(SEPARATION) + f64::from(width) / 2.0 + MARGIN;
        let mut any = false;
        for piece in &self.copper {
            if piece.kind != Kind::Track
                || !piece
                    .net
                    .as_deref()
                    .is_some_and(|known| known != net && self.class(known) == other)
            {
                continue;
            }
            let bounds = piece.bounds();
            let first = [
                (((bounds[0] - reach) / f64::from(FINE)).floor() as i32 - self.origin[0]).max(0),
                (((bounds[1] - reach) / f64::from(FINE)).floor() as i32 - self.origin[1]).max(0),
            ];
            let last = [
                (((bounds[2] + reach) / f64::from(FINE)).ceil() as i32 - self.origin[0])
                    .min(self.size[0] - 1),
                (((bounds[3] + reach) / f64::from(FINE)).ceil() as i32 - self.origin[1])
                    .min(self.size[1] - 1),
            ];
            for j in first[1]..=last[1] {
                for i in first[0]..=last[0] {
                    let p = [
                        f64::from((self.origin[0] + i) * FINE),
                        f64::from((self.origin[1] + j) * FINE),
                    ];
                    if piece.away(p) >= reach {
                        continue;
                    }
                    let cell = (j * self.size[0] + i) as usize;
                    for (side, cells) in barred.iter_mut().enumerate() {
                        if piece.layers & self.sides[side] != 0 {
                            cells[cell] = true;
                            any = true;
                        }
                    }
                }
            }
        }
        self.kept_apart |= any;
        any
    }

    /// Bars a net's copper from where the voltage between it and
    /// another net asks more room than the rule set's clearance, and
    /// from where its own voltage asks more room to the edge or to a
    /// screw than the rules do: the spacing the check holds it to. A
    /// track and a via of the net are kept by the wider of the two.
    fn bar(&mut self, net: &str, width: i32) {
        self.barred = None;
        let cells = (self.size[0] * self.size[1]) as usize;
        let mut barred = [vec![false; cells], vec![false; cells]];
        let mut any = self.bar_apart(net, width, &mut barred);
        let Some(own) = self.volts.get(net).copied() else {
            if any {
                self.barred = Some(barred);
            }
            return;
        };
        let half = f64::from(width.max(self.via[1])) / 2.0;
        // From the edge and from a screw, both taken at the ground's.
        let alone = self.rules.spacing_asked(own.from_ground()).distance;
        if alone > 0 {
            let from_edge = (f64::from(alone) + half + MARGIN) as f32;
            if f64::from(alone) > self.edge {
                for (cell, inside) in self.inside.iter().enumerate() {
                    if *inside < from_edge {
                        barred[0][cell] = true;
                        barred[1][cell] = true;
                        any = true;
                    }
                }
            }
            for (at, reach) in &self.screws {
                let reach = reach + f64::from(alone) + half + MARGIN;
                for j in 0..self.size[1] {
                    let y = f64::from((self.origin[1] + j) * FINE) - at[1];
                    if y.abs() > reach {
                        continue;
                    }
                    for i in 0..self.size[0] {
                        let x = f64::from((self.origin[0] + i) * FINE) - at[0];
                        if x.hypot(y) < reach {
                            let cell = (j * self.size[0] + i) as usize;
                            barred[0][cell] = true;
                            barred[1][cell] = true;
                            any = true;
                        }
                    }
                }
            }
            if any && self.kept_in.is_none_or(|known| alone > known.0) {
                self.kept_in = Some((alone, own.from_ground()));
            }
        }
        for piece in &self.copper {
            let Some(other) = piece
                .net
                .as_deref()
                .filter(|other| *other != net)
                .and_then(|other| self.volts.get(other))
            else {
                continue;
            };
            let between = own.between(other);
            if between.is_nan() {
                continue;
            }
            // As the check has it.
            let creep = self.rules.spacing_asked(between).distance;
            if f64::from(creep) <= self.clearance {
                continue;
            }
            any = true;
            if self.kept.is_none_or(|known| creep > known.0) {
                self.kept = Some((
                    creep,
                    between,
                    own.by <= Figure::Rest && other.by <= Figure::Rest,
                ));
            }
            let reach = f64::from(creep) + half + MARGIN;
            let bounds = piece.bounds();
            let first = [
                (((bounds[0] - reach) / f64::from(FINE)).floor() as i32 - self.origin[0]).max(0),
                (((bounds[1] - reach) / f64::from(FINE)).floor() as i32 - self.origin[1]).max(0),
            ];
            let last = [
                (((bounds[2] + reach) / f64::from(FINE)).ceil() as i32 - self.origin[0])
                    .min(self.size[0] - 1),
                (((bounds[3] + reach) / f64::from(FINE)).ceil() as i32 - self.origin[1])
                    .min(self.size[1] - 1),
            ];
            for j in first[1]..=last[1] {
                for i in first[0]..=last[0] {
                    let p = [
                        f64::from((self.origin[0] + i) * FINE),
                        f64::from((self.origin[1] + j) * FINE),
                    ];
                    if piece.away(p) >= reach {
                        continue;
                    }
                    let cell = (j * self.size[0] + i) as usize;
                    for (side, cells) in barred.iter_mut().enumerate() {
                        if piece.layers & self.sides[side] != 0 {
                            cells[cell] = true;
                        }
                    }
                }
            }
        }
        // From a part's own metal that is no pad of a net: at the
        // chassis's, or on the net the board says.
        for index in 0..self.hardware.len() {
            let hardware = &self.hardware[index];
            if hardware.net.as_deref() == Some(net) {
                continue;
            }
            let its = match &hardware.net {
                None => Span {
                    least: 0.0,
                    most: 0.0,
                    by: Figure::Ground,
                },
                Some(on) => match self.volts.get(on.as_str()) {
                    Some(span) => *span,
                    None => continue,
                },
            };
            let between = own.between(&its);
            if between.is_nan() {
                continue;
            }
            let creep = self.rules.spacing_asked(between).distance;
            if creep <= 0 || hardware.stands >= creep {
                continue;
            }
            let reach = f64::from(creep) + half + MARGIN;
            let bounds = hardware.shape.bounds();
            let first = [
                (((bounds[0] - reach) / f64::from(FINE)).floor() as i32 - self.origin[0]).max(0),
                (((bounds[1] - reach) / f64::from(FINE)).floor() as i32 - self.origin[1]).max(0),
            ];
            let last = [
                (((bounds[2] + reach) / f64::from(FINE)).ceil() as i32 - self.origin[0])
                    .min(self.size[0] - 1),
                (((bounds[3] + reach) / f64::from(FINE)).ceil() as i32 - self.origin[1])
                    .min(self.size[1] - 1),
            ];
            for j in first[1]..=last[1] {
                for i in first[0]..=last[0] {
                    let p = [
                        f64::from((self.origin[0] + i) * FINE),
                        f64::from((self.origin[1] + j) * FINE),
                    ];
                    if hardware.shape.away(p) >= reach {
                        continue;
                    }
                    let cell = (j * self.size[0] + i) as usize;
                    for (side, cells) in barred.iter_mut().enumerate() {
                        if hardware.shape.layers & self.sides[side] != 0 {
                            cells[cell] = true;
                            any = true;
                        }
                    }
                }
            }
            if self.kept_in.is_none_or(|known| creep > known.0) {
                self.kept_in = Some((creep, between));
            }
        }
        if any {
            self.barred = Some(barred);
        }
    }

    /// The routing grid's points on a piece of copper of the net being
    /// routed, on each side it is on.
    fn nodes_of(&self, piece: &Copper) -> Vec<Node> {
        let pitch = f64::from(STEP * FINE);
        let bounds = piece.bounds();
        let mut nodes = Vec::new();
        let mut nearest: Option<(f64, i32, i32)> = None;
        // A track is met on its middle line; a pad or a via anywhere on
        // its copper.
        let on = |away: f64| match piece.kind {
            Kind::Track => away + piece.r < 1.0,
            _ => away <= 0.0,
        };
        for cj in (bounds[1] / pitch).floor() as i32..=(bounds[3] / pitch).ceil() as i32 {
            for ci in (bounds[0] / pitch).floor() as i32..=(bounds[2] / pitch).ceil() as i32 {
                let away = piece.away([f64::from(ci) * pitch, f64::from(cj) * pitch]);
                if on(away) {
                    for side in 0..2 {
                        if piece.layers & self.sides[side] != 0 {
                            nodes.push((side, ci, cj));
                        }
                    }
                } else if nearest.is_none_or(|known| away < known.0) {
                    nearest = Some((away, ci, cj));
                }
            }
        }
        // A pad too small to hold a point of the grid is met at the
        // nearest one.
        if let (true, Kind::Pad, Some((_, ci, cj))) = (nodes.is_empty(), piece.kind, nearest) {
            for side in 0..2 {
                if piece.layers & self.sides[side] != 0 {
                    nodes.push((side, ci, cj));
                }
            }
        }
        nodes
    }

    /// The pieces a net's copper is in: places in `copper`, joined where
    /// they touch or a zone joins them.
    fn pieces_of(&self, net: &str) -> Vec<Vec<usize>> {
        let of: Vec<usize> = (0..self.copper.len())
            .filter(|index| self.copper[*index].net.as_deref() == Some(net))
            .collect();
        let mut group: Vec<usize> = (0..of.len()).collect();
        fn find(group: &mut [usize], mut item: usize) -> usize {
            while group[item] != item {
                group[item] = group[group[item]];
                item = group[item];
            }
            item
        }
        for a in 0..of.len() {
            for b in a + 1..of.len() {
                let (one, two) = (&self.copper[of[a]], &self.copper[of[b]]);
                let joined = (one.layers & two.layers != 0 && one.gap(two) <= 0.5)
                    || self.poured.contains(&(of[a], of[b]))
                    || self.poured.contains(&(of[b], of[a]));
                if joined {
                    let (ra, rb) = (find(&mut group, a), find(&mut group, b));
                    group[ra.max(rb)] = ra.min(rb);
                }
            }
        }
        let mut pieces: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (index, item) in of.iter().enumerate() {
            pieces
                .entry(find(&mut group, index))
                .or_default()
                .push(*item);
        }
        pieces.into_values().collect()
    }

    /// Looks for the cheapest way from any of one piece's points to any
    /// of the others', and lays it. Whether it found one.
    fn join(&mut self, net: &str, width: i32, from: &[usize], to: &[usize]) -> bool {
        let id = self.ids.get(net).copied().unwrap_or(NOBODY);
        let claims = self.claims_for(width);
        let through = self.claims_for(self.via[1]);
        let mut starts: BTreeMap<Node, usize> = BTreeMap::new();
        let mut ends: BTreeMap<Node, usize> = BTreeMap::new();
        // Where a pad with a hole of this net is, a way changes sides
        // for nothing.
        let mut holes: BTreeSet<(i32, i32)> = BTreeSet::new();
        for (which, list) in [(0, from), (1, to)] {
            for &index in list {
                let piece = &self.copper[index];
                let nodes = self.nodes_of(piece);
                let plated = piece.kind != Kind::Track && piece.layers == u8::MAX
                    || (piece.layers & self.sides[0] != 0 && piece.layers & self.sides[1] != 0);
                for node in nodes {
                    if plated {
                        holes.insert((node.1, node.2));
                    }
                    if which == 0 {
                        starts.entry(node).or_insert(index);
                    } else {
                        ends.entry(node).or_insert(index);
                    }
                }
            }
        }
        if starts.is_empty() || ends.is_empty() {
            return false;
        }
        let across = self.size[0] / STEP + 3;
        let down = self.size[1] / STEP + 3;
        let (c0, r0) = (
            self.origin[0].div_euclid(STEP) - 1,
            self.origin[1].div_euclid(STEP) - 1,
        );
        // A state is a point, a side and the way it was come to by; 8 is
        // by none.
        let state = |node: Node, way: usize| -> usize {
            ((((node.2 - r0) * across + (node.1 - c0)) as usize * 2 + node.0) * 9) + way
        };
        let count = (across * down) as usize * 2 * 9;
        let mut cost = vec![u32::MAX; count];
        let mut came: Vec<u32> = vec![u32::MAX; count];
        let mut heap = BinaryHeap::new();
        let known =
            |node: Node| node.1 >= c0 && node.2 >= r0 && node.1 < c0 + across && node.2 < r0 + down;
        for node in starts.keys() {
            if known(*node) {
                let at = state(*node, 8);
                cost[at] = 0;
                heap.push(Reverse((0u32, at)));
            }
        }
        let unpack = |at: usize| -> (Node, usize) {
            let way = at % 9;
            let rest = at / 9;
            let side = rest % 2;
            let cell = (rest / 2) as i32;
            ((side, cell % across + c0, cell / across + r0), way)
        };
        let mut reached = None;
        while let Some(Reverse((so_far, at))) = heap.pop() {
            if so_far > cost[at] {
                continue;
            }
            let (node, way) = unpack(at);
            if ends.contains_key(&node) {
                reached = Some(at);
                break;
            }
            let (fi, fj) = (node.1 * STEP, node.2 * STEP);
            for (next_way, (dx, dy)) in WAYS.iter().enumerate() {
                let next = (node.0, node.1 + dx, node.2 + dy);
                if !known(next) {
                    continue;
                }
                if !(1..=STEP).all(|k| self.free(claims, node.0, fi + dx * k, fj + dy * k, id)) {
                    continue;
                }
                let step = if dx * dy == 0 { STRAIGHT } else { DIAGONAL }
                    + if way == 8 || way == next_way { 0 } else { TURN };
                let to = state(next, next_way);
                if so_far + step < cost[to] {
                    cost[to] = so_far + step;
                    came[to] = at as u32;
                    heap.push(Reverse((so_far + step, to)));
                }
            }
            // To the other side: through a pad's hole, or a via.
            let other = (1 - node.0, node.1, node.2);
            let step = if holes.contains(&(node.1, node.2)) {
                Some(1)
            } else if self.free(through, 0, fi, fj, id) && self.free(through, 1, fi, fj, id) {
                Some(THROUGH)
            } else {
                None
            };
            if let Some(step) = step {
                let to = state(other, 8);
                if so_far + step < cost[to] {
                    cost[to] = so_far + step;
                    came[to] = at as u32;
                    heap.push(Reverse((so_far + step, to)));
                }
            }
        }
        let Some(mut at) = reached else {
            return false;
        };
        let mut way = vec![unpack(at).0];
        while came[at] != u32::MAX {
            at = came[at] as usize;
            way.push(unpack(at).0);
        }
        way.reverse();
        let first = starts[&way[0]];
        let last = ends[way.last().expect("a way has an end")];
        self.lay_way(net, width, &way, first, last, &holes);
        true
    }

    /// Lays a way as tracks, with a via wherever it changes sides away
    /// from a pad's hole.
    fn lay_way(
        &mut self,
        net: &str,
        width: i32,
        way: &[Node],
        first: usize,
        last: usize,
        holes: &BTreeSet<(i32, i32)>,
    ) {
        let end_of = |index: usize| -> Option<Point> {
            let piece = &self.copper[index];
            (piece.kind == Kind::Pad).then_some(piece.at)
        };
        let mut runs: Vec<(usize, Vec<Point>)> = Vec::new();
        let mut made_vias = Vec::new();
        for (index, node) in way.iter().enumerate() {
            let at = self.at(*node);
            match runs.last_mut() {
                Some((side, points)) if *side == node.0 => points.push(at),
                _ => {
                    if index > 0 && !holes.contains(&(node.1, node.2)) {
                        made_vias.push(at);
                    }
                    runs.push((node.0, vec![at]));
                }
            }
        }
        if let (Some(at), Some((_, points))) = (end_of(first), runs.first_mut()) {
            points.insert(0, at);
        }
        if let (Some(at), Some((_, points))) = (end_of(last), runs.last_mut()) {
            points.push(at);
        }
        let net_name = Some(net.to_owned());
        for at in made_vias {
            let via = Via {
                net: net.to_owned(),
                at,
                drill: self.via[0],
                size: self.via[1],
            };
            self.lay(Copper {
                kind: Kind::Via,
                net: net_name.clone(),
                of: usize::MAX - 1,
                layers: u8::MAX,
                core: vec![[f64::from(at[0]), f64::from(at[1])]],
                r: f64::from(via.size) / 2.0,
                name: format!("a via of {net}"),
                at,
            });
            self.vias.push(via);
        }
        for (side, points) in runs {
            // Only the corners are kept.
            let mut kept: Vec<Point> = Vec::new();
            for point in points {
                if kept.last() == Some(&point) {
                    continue;
                }
                if let [.., a, b] = kept.as_slice() {
                    let (ux, uy) = (i64::from(b[0] - a[0]), i64::from(b[1] - a[1]));
                    let (vx, vy) = (i64::from(point[0] - b[0]), i64::from(point[1] - b[1]));
                    if ux * vy - uy * vx == 0 && ux * vx + uy * vy > 0 {
                        kept.pop();
                    }
                }
                kept.push(point);
            }
            if kept.len() < 2 {
                continue;
            }
            for pair in kept.windows(2) {
                self.lay(Copper {
                    kind: Kind::Track,
                    net: net_name.clone(),
                    of: usize::MAX - 1,
                    layers: self.sides[side],
                    core: vec![
                        [f64::from(pair[0][0]), f64::from(pair[0][1])],
                        [f64::from(pair[1][0]), f64::from(pair[1][1])],
                    ],
                    r: f64::from(width) / 2.0,
                    name: format!("a track of {net}"),
                    at: pair[0],
                });
            }
            self.tracks.push(Track {
                net: net.to_owned(),
                layer: self.names[side].clone(),
                width,
                points: kept,
            });
        }
    }

    /// Joins a net's pieces until it is one, or no way is found for
    /// what is left. How many ways were made.
    fn route(&mut self, net: &str, width: i32) -> usize {
        self.bar(net, width);
        let mut made = 0;
        let mut given_up: BTreeSet<usize> = BTreeSet::new();
        loop {
            let pieces = self.pieces_of(net);
            if pieces.len() < 2 {
                return made;
            }
            // The smallest piece that has not been tried looks for the
            // rest.
            let Some(from) = pieces
                .iter()
                .filter(|piece| !given_up.contains(&piece[0]))
                .min_by_key(|piece| (piece.len(), piece[0]))
                .cloned()
            else {
                return made;
            };
            let to: Vec<usize> = pieces
                .iter()
                .filter(|piece| piece[0] != from[0])
                .flatten()
                .copied()
                .collect();
            if self.join(net, width, &from, &to) {
                made += 1;
                given_up.clear();
            } else {
                given_up.insert(from[0]);
            }
        }
    }
}

/// The order nets are routed in, for one try.
fn ordered(board: &Board, circuit: &Circuit, catalogue: &[Part], order: usize) -> Vec<String> {
    let mut long: BTreeMap<String, f64> = BTreeMap::new();
    for wire in board.airwires(circuit, catalogue) {
        *long.entry(wire.net).or_default() +=
            f64::from(wire.a[0] - wire.b[0]).hypot(f64::from(wire.a[1] - wire.b[1]));
    }
    let class = |net: &str| {
        circuit
            .nets
            .iter()
            .find(|known| known.name == net)
            .map_or(0, |known| match known.class.as_str() {
                "ground" => 2,
                "supply" => 1,
                _ => 0,
            })
    };
    let mut nets: Vec<(String, f64)> = long.into_iter().collect();
    nets.sort_by(|a, b| {
        let by_length = a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0));
        match order {
            // Signals by length, then the supplies, then the ground.
            0 => class(&a.0).cmp(&class(&b.0)).then(by_length),
            // The ground and the supplies first.
            1 => class(&b.0).cmp(&class(&a.0)).then(by_length),
            // The shortest first, whatever they are.
            _ => by_length,
        }
    });
    nets.into_iter().map(|(net, _)| net).collect()
}

/// One order of nets tried: what it left unrouted, how long its copper
/// is, the board, and the most it kept nets apart and in from the edge
/// with the voltage.
type Tried = (usize, i64, Board, Kept, bool);

/// The most nets were kept apart for the voltage between them (with
/// whether both were taken where they rest), and the most one was kept
/// from the edge and from a screw for its own.
type Kept = (Option<(i32, f64, bool)>, Option<(i32, f64)>);

/// What was kept for voltage, as an answer says it.
fn kept_said((apart, inside): Kept) -> Vec<String> {
    let mut said_of = Vec::new();
    if let Some((creep, between, at_rest)) = apart {
        said_of.push(format!(
            "nets far apart in voltage{} are kept apart by what that asks: up to {} for {}",
            if at_rest { " at rest" } else { "" },
            said(creep),
            eng(between, "V")
        ));
    }
    if let Some((creep, volts)) = inside {
        said_of.push(format!(
            "a net far from the ground is kept from the board's edge, from a screw in one of \
             its holes and from a part's own metal by what that asks: up to {} for {}",
            said(creep),
            eng(volts, "V")
        ));
    }
    said_of
}

impl Board {
    /// Routes every connection that is not made, on the front and the
    /// back, and says what it did. What has no way stays unrouted.
    pub(crate) fn route_all(
        &mut self,
        circuit: &Circuit,
        catalogue: &[Part],
        rest: Option<&OperatingPoint>,
    ) -> Result<Vec<String>, String> {
        if self.extent().is_none() {
            return Err("the board has no edge yet: give it an outline first".to_owned());
        }
        let before = self.airwires(circuit, catalogue).len();
        if before == 0 {
            return Ok(Vec::new());
        }
        // Three orders are tried, and the one that leaves least is kept.
        let mut best: Option<Tried> = None;
        for order in 0..3 {
            let mut tried = self.clone();
            let Some(mut router) = Router::new(&tried, circuit, catalogue, rest, true) else {
                break;
            };
            for net in ordered(&tried, circuit, catalogue, order) {
                let width = tried.width_at(circuit, &net, rest);
                match router.stars.get(&net).cloned() {
                    // Each stage's ground in itself, and no further.
                    Some(stages) => {
                        for stage in stages {
                            router.route(&stage, width);
                        }
                    }
                    None => {
                        router.route(&net, width);
                    }
                }
            }
            for track in &mut router.tracks {
                track.net = real(&track.net).to_owned();
            }
            for via in &mut router.vias {
                via.net = real(&via.net).to_owned();
            }
            let long: i64 = router
                .tracks
                .iter()
                .flat_map(|track| track.points.windows(2))
                .map(|pair| {
                    f64::from(pair[0][0] - pair[1][0]).hypot(f64::from(pair[0][1] - pair[1][1]))
                        as i64
                })
                .sum::<i64>()
                + router.vias.len() as i64 * 5_000;
            tried.tracks.append(&mut router.tracks);
            tried.vias.append(&mut router.vias);
            let left = tried.airwires(circuit, catalogue).len();
            if best
                .as_ref()
                .is_none_or(|known| (left, long) < (known.0, known.1))
            {
                best = Some((
                    left,
                    long,
                    tried,
                    (router.kept, router.kept_in),
                    router.kept_apart,
                ));
            }
            if left == 0 && order == 0 {
                break;
            }
        }
        let Some((left, _, routed, kept, kept_apart)) = best else {
            return Ok(Vec::new());
        };
        let (tracks, vias) = (
            routed.tracks.len() - self.tracks.len(),
            routed.vias.len() - self.vias.len(),
        );
        *self = routed;
        let mut changes = Vec::new();
        if tracks > 0 {
            changes.push(format!(
                "{} of {before} connection{} routed, in {tracks} track{} and {vias} via{}",
                before - left,
                if before == 1 { " is" } else { "s are" },
                if tracks == 1 { "" } else { "s" },
                if vias == 1 { "" } else { "s" }
            ));
        }
        // What of it follows the run at rest, said by net.
        if let Some(rest) = rest {
            let mut wide: BTreeMap<String, i32> = BTreeMap::new();
            for track in &self.tracks[self.tracks.len() - tracks..] {
                if track.width > self.width_of(circuit, &track.net) {
                    wide.insert(track.net.clone(), track.width);
                }
            }
            for (net, width) in wide {
                changes.push(format!(
                    "{net} is {} wide for the {} it carries at rest",
                    said(width),
                    eng(Self::current_of(circuit, rest, &net), "A")
                ));
            }
        }
        changes.extend(kept_said(kept));
        if kept_apart {
            changes.push(format!(
                "a supply's track and a signal's are kept {} apart, as `separation` asks",
                said(SEPARATION)
            ));
        }
        // What a star leaves for the hand is said as that, and not as a
        // way that was not found.
        let starred = self.starred(circuit, &self.pads(circuit, catalogue));
        let mut left_of: BTreeMap<String, usize> = BTreeMap::new();
        for wire in self.airwires(circuit, catalogue) {
            *left_of.entry(wire.net).or_default() += 1;
        }
        for star in &starred {
            let Some(count) = left_of.remove(&star.net) else {
                continue;
            };
            changes.push(format!(
                "{net} is left for the hand where `star_ground` asks each stage its own way \
                 back: the ground of each of {stages} is joined in itself where a way was found, and \
                 to nothing of another's, and {count} connection{s} of {net} {are} not made. {star}{loose}",
                net = star.net,
                stages = star.stages.join(", "),
                s = if count == 1 { "" } else { "s" },
                are = if count == 1 { "is" } else { "are" },
                star = match &star.star {
                    Some(pad) => format!(
                        "Lay a track from each stage to {pad} along points (`route` with \
                         `points`), each ending on the pad apart from the others: two that \
                         touch there are one way to the check"
                    ),
                    None => format!(
                        "There is not one placed pad for the wire of {} to meet at: put one \
                         (`pad`) and lay a track from each stage to it",
                        star.net
                    ),
                },
                loose = if star.loose.is_empty() {
                    String::new()
                } else {
                    format!(
                        ". Of no stage, and joined to nothing: {}",
                        star.loose.join(", ")
                    )
                }
            ));
        }
        let left: usize = left_of.values().sum();
        if left > 0 {
            changes.push(format!(
                "no way was found for {left} connection{}, on {}: move a part, or route {} by \
                 hand",
                if left == 1 { "" } else { "s" },
                left_of.keys().cloned().collect::<Vec<_>>().join(", "),
                if left == 1 { "it" } else { "them" }
            ));
        }
        Ok(changes)
    }

    /// Routes from one pad to another of its net, and says what it did.
    pub(crate) fn route_between(
        &mut self,
        circuit: &Circuit,
        catalogue: &[Part],
        from: &str,
        to: &str,
        width: Option<i32>,
        rest: Option<&OperatingPoint>,
    ) -> Result<String, String> {
        if self.extent().is_none() {
            return Err("the board has no edge yet: give it an outline first".to_owned());
        }
        let pads = self.pads(circuit, catalogue);
        let find = |name: &str| {
            pads.iter()
                .position(|pad| pad.name() == name || pad.pins.iter().any(|pin| pin == name))
                .ok_or_else(|| {
                    format!("there is no placed pad `{name}`: name one as R1.1, port in or pad gnd")
                })
        };
        let (a, b) = (find(from)?, find(to)?);
        let (Some(net), Some(other)) = (pads[a].net.clone(), pads[b].net.clone()) else {
            return Err(format!("{from} and {to} are not both on a net"));
        };
        if net != other {
            return Err(format!(
                "{from} is on {net} and {to} on {other}: a track joins pads of one net"
            ));
        }
        let width = width.unwrap_or_else(|| self.width_at(circuit, &net, rest));
        let mut router =
            Router::new(self, circuit, catalogue, rest, false).expect("it has an edge");
        router.bar(&net, width);
        // The pads come first in the copper, in the order of `pads`.
        let pieces = router.pieces_of(&net);
        let piece_of = |pad: usize| {
            pieces
                .iter()
                .find(|piece| piece.contains(&pad))
                .cloned()
                .unwrap_or_else(|| vec![pad])
        };
        let (one, two) = (piece_of(a), piece_of(b));
        if one == two {
            return Err(format!("{from} and {to} are joined already"));
        }
        if !router.join(&net, width, &one, &two) {
            return Err(format!(
                "no way was found from {from} to {to} that keeps {} from everything else{}: \
                 move a part, or say the points",
                said(router.clearance as i32),
                [
                    router.kept.map(|(creep, between, at_rest)| format!(
                        ", and up to {} from nets {} from it{}",
                        said(creep),
                        eng(between, "V"),
                        if at_rest { " at rest" } else { "" }
                    )),
                    router.kept_in.map(|(creep, volts)| format!(
                        ", and {} from the edge and from a screw for the {} on it",
                        said(creep),
                        eng(volts, "V")
                    )),
                ]
                .into_iter()
                .flatten()
                .collect::<String>()
            ));
        }
        let (tracks, vias) = (router.tracks.len(), router.vias.len());
        self.tracks.append(&mut router.tracks);
        self.vias.append(&mut router.vias);
        Ok(format!(
            "{from} is joined to {to} on {net}, {} wide{}",
            said(width),
            match (tracks, vias) {
                (_, 0) => String::new(),
                (_, 1) => ", through 1 via".to_owned(),
                (_, count) => format!(", through {count} vias"),
            }
        ))
    }
}
