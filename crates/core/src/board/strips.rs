//! Stripboard: a board of copper strips with holes a tenth of an inch
//! apart, for those who build that way.
//!
//! A stripboard is a board with `strips` in place of tracks: how many
//! holes across and down, which way the strips run, where they are cut
//! and which holes a wire links. Parts are placed as on any board, their
//! leads in holes. What is connected is worked out from the strips: a
//! strip joins every lead along it between two cuts, and a link joins
//! two strips. That is held against the circuit like copper is.
//!
//! Holes are counted from 1, across from the left and down from the top,
//! seen from the side the parts are on; the strips are on the other.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::left::{PadAt, devices};
use super::room::{Room, overlap};
use super::rules::{Fault, place};
use super::{Board, Point};
use crate::circuit::{Circuit, natural_order};
use crate::parts::Part;

/// From one hole to the next.
pub const PITCH: i32 = 2_540;
/// How far a lead may be from the middle of its hole: a part with leads
/// 5 mm apart goes into holes 5.08 mm apart.
const SLACK: i32 = 300;

/// A hole: across, then down, from 1.
pub type Hole = [u16; 2];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strips {
    /// How many holes across and down.
    pub across: u16,
    pub down: u16,
    /// Which way the strips run: `across` unless said, or `down`.
    #[serde(default = "across", skip_serializing_if = "is_across")]
    pub run: String,
    /// Holes where the strip is cut.
    #[serde(default)]
    pub cuts: Vec<Hole>,
    /// Wires on the parts' side, each from one hole to another.
    #[serde(default)]
    pub links: Vec<[Hole; 2]>,
}

fn across() -> String {
    "across".to_owned()
}

fn is_across(run: &String) -> bool {
    run == "across"
}

/// A hole in words: `5,3`.
pub fn hole_said(hole: Hole) -> String {
    format!("{},{}", hole[0], hole[1])
}

impl Strips {
    pub fn new(across: u16, down: u16) -> Self {
        Self {
            across,
            down,
            run: "across".to_owned(),
            cuts: Vec::new(),
            links: Vec::new(),
        }
    }

    /// Where a hole is on the board.
    pub fn at(hole: Hole) -> Point {
        [
            i32::from(hole[0]) * PITCH - PITCH / 2,
            i32::from(hole[1]) * PITCH - PITCH / 2,
        ]
    }

    /// The hole a point is in, if it is near enough to the middle of one.
    pub fn hole_of(&self, point: Point) -> Option<Hole> {
        // Hole 1 is half a pitch in, so each hole is the middle of its
        // own pitch of board.
        let nearest = |value: i32| value.div_euclid(PITCH) + 1;
        let (c, r) = (nearest(point[0]), nearest(point[1]));
        let hole = [u16::try_from(c).ok()?, u16::try_from(r).ok()?];
        let at = Self::at(hole);
        ((1..=self.across).contains(&hole[0])
            && (1..=self.down).contains(&hole[1])
            && (at[0] - point[0]).abs() <= SLACK
            && (at[1] - point[1]).abs() <= SLACK)
            .then_some(hole)
    }

    /// The board's edge: half a pitch about the holes.
    pub fn outline(&self) -> Vec<Point> {
        let (wide, tall) = (i32::from(self.across) * PITCH, i32::from(self.down) * PITCH);
        vec![[0, 0], [wide, 0], [wide, tall], [0, tall]]
    }

    /// Along the strip and which strip, for a hole.
    fn along(&self, hole: Hole) -> (u16, u16) {
        if self.run == "down" {
            (hole[1], hole[0])
        } else {
            (hole[0], hole[1])
        }
    }

    /// The piece of strip a hole is on, as a number of its own; none for
    /// a hole that is cut.
    pub fn piece_of(&self, hole: Hole) -> Option<usize> {
        if self.cuts.contains(&hole) {
            return None;
        }
        let (along, strip) = self.along(hole);
        // The cuts of this strip before the hole number its pieces.
        let before = self
            .cuts
            .iter()
            .filter(|cut| {
                let (at, of) = self.along(**cut);
                of == strip && at < along
            })
            .count();
        let longest = usize::from(self.across.max(self.down)) + 1;
        Some(usize::from(strip) * longest + before)
    }

    /// Which pieces of strip are one conductor: for each piece that
    /// matters, the least number among those the links join it to.
    fn joined(&self) -> BTreeMap<usize, usize> {
        let mut group: BTreeMap<usize, usize> = BTreeMap::new();
        fn find(group: &BTreeMap<usize, usize>, mut piece: usize) -> usize {
            while let Some(next) = group.get(&piece).filter(|next| **next != piece) {
                piece = *next;
            }
            piece
        }
        for link in &self.links {
            if let (Some(a), Some(b)) = (self.piece_of(link[0]), self.piece_of(link[1])) {
                let (a, b) = (find(&group, a), find(&group, b));
                group.insert(a.max(b), a.min(b));
            }
        }
        let pieces: Vec<usize> = group.keys().copied().collect();
        pieces
            .into_iter()
            .map(|piece| (piece, find(&group, piece)))
            .collect()
    }

    /// The conductor a hole is on.
    pub fn conductor(&self, hole: Hole) -> Option<usize> {
        let piece = self.piece_of(hole)?;
        Some(self.joined().get(&piece).copied().unwrap_or(piece))
    }
}

impl Board {
    /// On a stripboard: the pads of each net by the conductor they are
    /// on. A lead in no hole is a piece of its own.
    pub(super) fn strip_pieces(
        &self,
        strips: &Strips,
        pads: &[PadAt],
    ) -> BTreeMap<String, Vec<Vec<usize>>> {
        let joined = strips.joined();
        let mut nets: BTreeMap<&str, BTreeMap<(usize, usize), Vec<usize>>> = BTreeMap::new();
        for (index, pad) in pads.iter().enumerate() {
            let Some(net) = &pad.net else {
                continue;
            };
            let on = strips
                .hole_of(pad.at)
                .and_then(|hole| strips.piece_of(hole))
                .map(|piece| joined.get(&piece).copied().unwrap_or(piece));
            let key = match on {
                Some(conductor) => (0, conductor),
                None => (1, index),
            };
            nets.entry(net)
                .or_default()
                .entry(key)
                .or_default()
                .push(index);
        }
        nets.into_iter()
            .map(|(net, pieces)| (net.to_owned(), pieces.into_values().collect()))
            .collect()
    }

    /// What about a stripboard is not its circuit, or cannot be built.
    pub(super) fn strip_faults(
        &self,
        strips: &Strips,
        circuit: &Circuit,
        catalogue: &[Part],
    ) -> Vec<Fault> {
        let mut faults = Vec::new();
        let fault = |rule, about: &str, at, text: String| Fault {
            rule,
            about: about.to_owned(),
            at: Some(at),
            text: format!("{text}, at {}", place(at)),
        };
        let mut unrouted: BTreeMap<String, (usize, Point)> = BTreeMap::new();
        for wire in self.airwires(circuit, catalogue) {
            unrouted.entry(wire.net.clone()).or_insert((0, wire.a)).0 += 1;
        }
        for (net, (count, at)) in unrouted {
            faults.push(fault(
                "unrouted",
                &net,
                at,
                format!(
                    "net {net} has {count} connection{} not made, the first",
                    if count == 1 { "" } else { "s" }
                ),
            ));
        }
        let pads = self.pads(circuit, catalogue);
        let mut in_hole: BTreeMap<Hole, &PadAt> = BTreeMap::new();
        let mut on: BTreeMap<usize, Vec<&PadAt>> = BTreeMap::new();
        for pad in &pads {
            let Some(hole) = strips.hole_of(pad.at) else {
                faults.push(fault(
                    "strip",
                    &pad.of,
                    pad.at,
                    format!("{} is in no hole of the board", pad.name()),
                ));
                continue;
            };
            if let Some(other) = in_hole.insert(hole, pad) {
                faults.push(fault(
                    "strip",
                    &pad.of,
                    pad.at,
                    format!(
                        "{} and {} are in one hole, {}",
                        other.name(),
                        pad.name(),
                        hole_said(hole)
                    ),
                ));
            }
            match strips.conductor(hole) {
                Some(conductor) => on.entry(conductor).or_default().push(pad),
                None => faults.push(fault(
                    "strip",
                    &pad.of,
                    pad.at,
                    format!(
                        "{} is in hole {}, where the strip is cut",
                        pad.name(),
                        hole_said(hole)
                    ),
                )),
            }
        }
        // A conductor with leads of two nets is a short.
        for leads in on.values() {
            let Some(first) = leads.iter().find(|pad| pad.net.is_some()) else {
                continue;
            };
            let mut told = BTreeSet::new();
            for pad in leads {
                if let (Some(net), Some(other)) = (&pad.net, &first.net)
                    && net != other
                    && told.insert(net.clone())
                {
                    faults.push(fault(
                        "short",
                        net,
                        pad.at,
                        format!(
                            "{} (net {net}) is on the same strip as {} (net {other})",
                            pad.name(),
                            first.name()
                        ),
                    ));
                }
            }
        }
        for link in &strips.links {
            for end in link {
                if strips.cuts.contains(end) {
                    faults.push(fault(
                        "strip",
                        "link",
                        Strips::at(*end),
                        format!(
                            "a link ends in hole {}, where the strip is cut",
                            hole_said(*end)
                        ),
                    ));
                } else if let Some(pad) = in_hole.get(end) {
                    faults.push(fault(
                        "strip",
                        "link",
                        Strips::at(*end),
                        format!(
                            "a link ends in hole {}, where {} is",
                            hole_said(*end),
                            pad.name()
                        ),
                    ));
                }
            }
        }
        let rooms = self.rooms();
        for (index, room) in rooms.iter().enumerate() {
            for other in &rooms[index + 1..] {
                if room.clashes(other, 0) {
                    let [l, t, r, b] = room.yard;
                    faults.push(fault(
                        "courtyard",
                        &room.name,
                        [(l + r) / 2, (t + b) / 2],
                        format!("{} and {} take the same room", room.name, other.name),
                    ));
                }
            }
        }
        faults
    }

    /// The list a builder works from: the board's size, each cut, each
    /// link, and each part with the holes its leads go in.
    pub fn strips_text(&self, circuit: &Circuit, catalogue: &[Part]) -> Option<String> {
        let strips = self.strips.as_ref()?;
        let mut text = format!(
            "stripboard, {} holes across and {} down, the strips running {}; holes are counted \
             from the top left, seen from the parts' side\n",
            strips.across, strips.down, strips.run
        );
        let mut cuts = strips.cuts.clone();
        cuts.sort_by_key(|cut| (cut[1], cut[0]));
        text.push_str(&format!(
            "cuts ({}){}\n",
            cuts.len(),
            cuts.iter()
                .map(|cut| format!(" {}", hole_said(*cut)))
                .collect::<String>()
        ));
        text.push_str(&format!("links ({})", strips.links.len()));
        for link in &strips.links {
            text.push_str(&format!(" {}-{}", hole_said(link[0]), hole_said(link[1])));
        }
        text.push('\n');
        let mut parts: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut order = Vec::new();
        for pad in self.pads(circuit, catalogue) {
            let hole = strips
                .hole_of(pad.at)
                .map_or_else(|| "no hole".to_owned(), hole_said);
            if !parts.contains_key(&pad.of) {
                order.push(pad.of.clone());
            }
            parts
                .entry(pad.of.clone())
                .or_default()
                .push(format!("{} in {hole}", pad.pad));
        }
        order.sort_by(|a, b| natural_order(a, b));
        for name in order {
            text.push_str(&format!("  {name}: {}\n", parts[&name].join(", ")));
        }
        Some(text)
    }
}

// Laying a circuit out on strips.

/// What is in a hole while a layout is made: nothing, a lead or a link's
/// end of a net, or a cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum In {
    Free,
    Net(usize),
    Cut,
}

/// The grid a layout is made on, larger than it will need, strips
/// running across.
struct Lay {
    wide: i32,
    tall: i32,
    cells: Vec<In>,
    /// What was changed, to take a try back.
    log: Vec<(usize, In)>,
    links: Vec<[[i32; 2]; 2]>,
    cuts: usize,
    /// The box of what is used: left, top, right, bottom.
    used: Option<[i32; 4]>,
    /// The box of every hole that is not free: only that is looked
    /// through, so how large the grid is changes neither a layout nor
    /// the time it takes. Left, top, right, bottom; right is less than
    /// left while nothing is used.
    extent: [i32; 4],
    /// The holes each net is in.
    of_net: BTreeMap<usize, Vec<usize>>,
    /// The boxes of holes that parts' bodies are over: no link ends
    /// under one.
    under: Vec<[i32; 4]>,
}

/// Where a layout was, to take a try back to: how much was changed, how
/// many links and cuts there were, and the box of what was used.
type Mark = (usize, usize, usize, [i32; 4]);

/// A link that could be made: how far it goes down and how far from the
/// middle of what is laid it is, and its two ends.
type Link = ((i32, i32), [i32; 2], [i32; 2]);

/// A way a part can be turned: how far, its leads as holes from its
/// first with their nets, and where the first is from its middle.
type Turned = (u16, Vec<([i32; 2], usize)>, Point);
/// Where a part was laid: which, how turned, the hole of its first lead
/// on the working grid, and where that lead is from its middle.
type Set = (usize, u16, [i32; 2], Point);

/// The best place found for a part so far: its cost, how it is turned,
/// its first lead's hole, where that lead is from its middle, and the
/// holes its body is over.
type Found = (i32, u16, [i32; 2], Point, Option<[i32; 4]>);

/// A part to lay, with each way it can be turned.
struct Laid {
    index: usize,
    turns: Vec<Turned>,
}

impl Lay {
    fn new(wide: i32, tall: i32) -> Self {
        Self {
            wide,
            tall,
            cells: vec![In::Free; (wide * tall) as usize],
            log: Vec::new(),
            links: Vec::new(),
            cuts: 0,
            used: None,
            extent: [wide, tall, -1, -1],
            of_net: BTreeMap::new(),
            under: Vec::new(),
        }
    }

    fn get(&self, c: i32, r: i32) -> In {
        self.cells[(r * self.wide + c) as usize]
    }

    fn set(&mut self, c: i32, r: i32, what: In) {
        let cell = (r * self.wide + c) as usize;
        self.log.push((cell, self.cells[cell]));
        self.cells[cell] = what;
        let [left, top, right, bottom] = self.extent;
        self.extent = [left.min(c), top.min(r), right.max(c), bottom.max(r)];
        if let In::Net(net) = what {
            self.of_net.entry(net).or_default().push(cell);
        }
    }

    fn inside(&self, c: i32, r: i32) -> bool {
        c >= 0 && r >= 0 && c < self.wide && r < self.tall
    }

    /// The piece of strip a hole is on: from where to where.
    /// Beyond the box of what is used every hole is free, so a piece
    /// with no cut inside it runs to the board's end.
    fn piece(&self, c: i32, r: i32) -> (i32, i32) {
        let mut left = c;
        while left > self.extent[0] && self.get(left - 1, r) != In::Cut {
            left -= 1;
        }
        if left <= self.extent[0] {
            left = 0;
        }
        let mut right = c;
        while right < self.extent[2] && self.get(right + 1, r) != In::Cut {
            right += 1;
        }
        if right >= self.extent[2] {
            right = self.wide - 1;
        }
        (left, right)
    }

    /// Puts a lead of a net in a hole, cutting the strip beside it where
    /// another net is on it. Whether it could.
    fn put(&mut self, c: i32, r: i32, net: usize) -> bool {
        if !self.inside(c, r) || self.get(c, r) != In::Free {
            return false;
        }
        for step in [-1, 1] {
            let mut x = c + step;
            // Beyond what is used there is nothing to meet.
            while if step < 0 {
                x >= self.extent[0]
            } else {
                x <= self.extent[2]
            } {
                match self.get(x, r) {
                    In::Cut => break,
                    In::Net(other) if other == net => break,
                    In::Net(_) => {
                        // The cut goes in the free hole nearest the other
                        // net's lead.
                        let mut cut = x - step;
                        if cut == c || self.get(cut, r) != In::Free {
                            return false;
                        }
                        while cut - step != c && self.get(cut - step, r) == In::Free {
                            // Nearer the lead being put leaves the other
                            // net more of the strip.
                            if (cut - c).abs() <= 1 {
                                break;
                            }
                            cut -= step;
                        }
                        self.set(cut, r, In::Cut);
                        self.cuts += 1;
                        break;
                    }
                    In::Free => x += step,
                }
            }
        }
        self.set(c, r, In::Net(net));
        true
    }

    /// The pieces of strip a net is on, each with its row and its ends.
    fn pieces_of(&self, net: usize) -> Vec<(i32, i32, i32)> {
        let mut pieces = BTreeSet::new();
        for cell in self.of_net.get(&net).into_iter().flatten() {
            let (c, r) = (*cell as i32 % self.wide, *cell as i32 / self.wide);
            let (left, right) = self.piece(c, r);
            pieces.insert((r, left, right));
        }
        pieces.into_iter().collect()
    }

    /// Whether a net can still be reached: a piece of its strip has a
    /// free hole that no part's body is over, for a lead or a link's end.
    fn open_to(&self, net: usize) -> bool {
        self.pieces_of(net).iter().any(|(r, left, right)| {
            (*left..=*right).any(|c| {
                self.get(c, *r) == In::Free
                    && !self
                        .under
                        .iter()
                        .any(|[l, t, rgt, b]| (*l..=*rgt).contains(&c) && (*t..=*b).contains(r))
            })
        })
    }

    /// Joins the pieces of a net with links until it is one conductor.
    /// How many links, or none if it cannot.
    fn join(&mut self, net: usize) -> Option<usize> {
        let open = |lay: &Self, c: i32, r: i32| {
            lay.get(c, r) == In::Free
                && !lay
                    .under
                    .iter()
                    .any(|[l, t, rgt, b]| (*l..=*rgt).contains(&c) && (*t..=*b).contains(&r))
        };
        let mut made = 0;
        loop {
            let pieces = self.pieces_of(net);
            // Which pieces the links already join.
            let mut group: Vec<usize> = (0..pieces.len()).collect();
            let piece_at = |hole: [i32; 2]| {
                pieces.iter().position(|(r, left, right)| {
                    *r == hole[1] && (*left..=*right).contains(&hole[0])
                })
            };
            for link in &self.links {
                if let (Some(a), Some(b)) = (piece_at(link[0]), piece_at(link[1])) {
                    let (ga, gb) = (group[a], group[b]);
                    for g in &mut group {
                        if *g == ga.max(gb) {
                            *g = ga.min(gb);
                        }
                    }
                }
            }
            let Some(apart) = (0..pieces.len()).find(|index| group[*index] != group[0]) else {
                return Some(made);
            };
            // The shortest link from the first group to that one. A link
            // is upright and over no part; of two as short, the one
            // nearer the middle of what is laid, so that where it goes
            // does not follow from how large the grid is.
            let [used_left, _, used_right, _] = self.extent;
            let middle = (used_left + used_right) / 2;
            let mut best: Option<Link> = None;
            for (a, one) in pieces.iter().enumerate() {
                if group[a] != group[0] {
                    continue;
                }
                for (b, two) in pieces.iter().enumerate() {
                    if group[b] != group[apart] {
                        continue;
                    }
                    for c in one.1.max(two.1)..=one.2.min(two.2) {
                        if !open(self, c, one.0)
                            || !open(self, c, two.0)
                            || self.under.iter().any(|[l, t, rgt, b]| {
                                (*l..=*rgt).contains(&c)
                                    && *t <= one.0.max(two.0)
                                    && *b >= one.0.min(two.0)
                            })
                        {
                            continue;
                        }
                        let cost = ((one.0 - two.0).abs(), (c - middle).abs());
                        if best.is_none_or(|known| cost < known.0) {
                            best = Some((cost, [c, one.0], [c, two.0]));
                        }
                    }
                }
            }
            let (_, from, to) = best?;
            self.set(from[0], from[1], In::Net(net));
            self.set(to[0], to[1], In::Net(net));
            self.links.push([from, to]);
            made += 1;
        }
    }

    /// Takes everything back to a mark.
    fn back(&mut self, mark: Mark) {
        while self.log.len() > mark.0 {
            let (cell, was) = self.log.pop().expect("longer than the mark");
            if let In::Net(net) = self.cells[cell]
                && let Some(holes) = self.of_net.get_mut(&net)
            {
                holes.pop();
            }
            self.cells[cell] = was;
        }
        self.links.truncate(mark.1);
        self.cuts = mark.2;
        self.extent = mark.3;
    }

    fn mark(&self) -> Mark {
        (self.log.len(), self.links.len(), self.cuts, self.extent)
    }

    /// The box of what was used at a mark and everything changed since.
    fn grown(&self, before: Option<[i32; 4]>, mark: Mark) -> Option<[i32; 4]> {
        let mut bounds = before;
        for (cell, _) in &self.log[mark.0..] {
            let (c, r) = (*cell as i32 % self.wide, *cell as i32 / self.wide);
            bounds = Some(match bounds {
                None => [c, r, c, r],
                Some([l, t, rgt, b]) => [l.min(c), t.min(r), rgt.max(c), b.max(r)],
            });
        }
        bounds
    }

    /// The box of every hole that is used.
    fn bounds(&self) -> Option<[i32; 4]> {
        (self.extent[2] >= self.extent[0]).then_some(self.extent)
    }
}

/// What links cost for their length: one that is not upright crosses
/// what stands between its ends, and a long one is in the way.
fn long(links: &[[[i32; 2]; 2]]) -> i32 {
    links
        .iter()
        .map(|[a, b]| (a[0] - b[0]).abs() * 6 + ((a[1] - b[1]).abs() - 1).max(0) * 2)
        .sum()
}

/// What a board of that box costs: its holes, and a little for being
/// long and thin, which is harder to fit in a box. One more than
/// `SLENDER` times as long as it is wide costs what a board that much
/// wider would: nothing else keeps a layout from being one long row.
fn area(bounds: Option<[i32; 4]>) -> i32 {
    bounds.map_or(0, |[l, t, r, b]| {
        let (wide, tall) = (r - l + 1, b - t + 1);
        let (long, short) = (wide.max(tall), wide.min(tall));
        long * short.max((long + SLENDER - 1) / SLENDER) + (long - short) * 2
    })
}

/// How many times as long as it is wide a stripboard may be before its
/// length costs it as if it were wider. Ours.
const SLENDER: i32 = 3;
/// How many holes across and down a layout is worked out on: the
/// largest a stripboard may be (`Board::problems`).
const MOST: i32 = 200;
/// How far beyond what is laid a part's first lead is tried, in holes:
/// room for a cut and a free hole each side of it.
const NEAR: i32 = 3;
/// How many parts a layout is started from: every one of a circuit that
/// has no more, and otherwise the ones joined to most others, fewer the
/// more parts there are. A budget of ours, said in the answer where it
/// leaves parts untried.
const STARTS: usize = 12;

/// What it costs a place to shut a net in that parts still to come are
/// on: more than any board, so that it is taken only where there is no
/// other.
const SHUT: i32 = 1_000_000;

/// What a link and a cut cost a layout, in holes of board.
const LINK: i32 = 14;
const CUT: i32 = 6;

impl Board {
    /// The cheapest layout found on a grid of so many holes, starting
    /// from each of `starts` in turn and laying the rest in the order
    /// they are joined to what is laid. None if none fits the grid.
    fn strips_laid(
        tried: &Board,
        parts: &[Laid],
        starts: &[usize],
        wide: i32,
        tall: i32,
    ) -> Option<(i32, Vec<Set>, Lay)> {
        let mut best: Option<(i32, Vec<Set>, Lay)> = None;
        for &start in starts {
            let mut lay = Lay::new(wide, tall);
            let mut placed: Vec<Set> = Vec::new();
            let mut rooms: Vec<Room> = Vec::new();
            let mut waiting: Vec<usize> = (0..parts.len()).collect();
            let mut on_board: BTreeSet<usize> = BTreeSet::new();
            let mut next = Some(start);
            let mut failed = false;
            while let Some(which) = next {
                waiting.retain(|other| *other != which);
                let part = &parts[which];
                let before = lay.bounds();
                let reach = before.unwrap_or([wide / 2, tall / 2, wide / 2, tall / 2]);
                let mut found: Option<Found> = None;
                for (turn, leads, first) in &part.turns {
                    // Its room when its first lead is in hole 0, 0.
                    let room = room_at(tried, part.index, *turn, [0, 0], *first);
                    for r in (reach[1] - NEAR).max(0)..=(reach[3] + NEAR).min(tall - 1) {
                        for c in (reach[0] - NEAR).max(0)..=(reach[2] + NEAR).min(wide - 1) {
                            if leads.iter().any(|(hole, _)| {
                                let (x, y) = (c + hole[0], r + hole[1]);
                                !lay.inside(x, y) || lay.get(x, y) != In::Free
                            }) {
                                continue;
                            }
                            // Everything is on the parts' side, so two are
                            // in each other's way where their boxes meet.
                            if room.as_ref().is_some_and(|room| {
                                let [l, t, rgt, b] = room.yard;
                                let (dx, dy) = (c * PITCH, r * PITCH);
                                let yard = [l + dx, t + dy, rgt + dx, b + dy];
                                rooms.iter().any(|other| overlap(yard, other.yard))
                            }) {
                                continue;
                            }
                            // The holes its body is over: no link may end
                            // there, now or later.
                            let over = room.as_ref().map(|room| {
                                let [l, t, rgt, b] = room.yard;
                                let first = |low: i32| {
                                    (low - PITCH / 2).div_euclid(PITCH)
                                        + i32::from((low - PITCH / 2).rem_euclid(PITCH) != 0)
                                };
                                let last = |high: i32| (high - PITCH / 2).div_euclid(PITCH);
                                [first(l) + c, first(t) + r, last(rgt) + c, last(b) + r]
                            });
                            if over.is_some_and(|[l, t, rgt, b]| {
                                lay.links.iter().any(|[from, to]| {
                                    (l..=rgt).contains(&from[0])
                                        && t <= from[1].max(to[1])
                                        && b >= from[1].min(to[1])
                                })
                            }) {
                                continue;
                            }
                            let mark = lay.mark();
                            let (links, cuts) = (lay.links.len(), lay.cuts);
                            lay.under.extend(over);
                            let mut fine = leads
                                .iter()
                                .all(|(hole, net)| lay.put(c + hole[0], r + hole[1], *net));
                            if fine {
                                let mut joined = BTreeSet::new();
                                for (_, net) in leads {
                                    if joined.insert(*net) && lay.join(*net).is_none() {
                                        fine = false;
                                        break;
                                    }
                                }
                            }
                            if fine {
                                // A net that parts still to come are on
                                // is not to be shut in.
                                let shut = leads
                                    .iter()
                                    .map(|(_, net)| *net)
                                    .collect::<BTreeSet<_>>()
                                    .into_iter()
                                    .filter(|net| {
                                        waiting.iter().any(|other| {
                                            parts[*other].turns[0]
                                                .1
                                                .iter()
                                                .any(|(_, theirs)| theirs == net)
                                        }) && !lay.open_to(*net)
                                    })
                                    .count() as i32;
                                let cost = shut * SHUT
                                    + (lay.links.len() - links) as i32 * LINK
                                    + long(&lay.links[links..])
                                    + (lay.cuts - cuts) as i32 * CUT
                                    + area(lay.grown(before, mark))
                                    - area(before);
                                if found.is_none_or(|known| cost < known.0) {
                                    found = Some((cost, *turn, [c, r], *first, over));
                                }
                            }
                            lay.back(mark);
                            if over.is_some() {
                                lay.under.pop();
                            }
                        }
                    }
                }
                let Some((_, turn, base, first, over)) = found else {
                    failed = true;
                    break;
                };
                lay.under.extend(over);
                let leads = &part
                    .turns
                    .iter()
                    .find(|(known, ..)| *known == turn)
                    .expect("found among them")
                    .1;
                for (hole, net) in leads {
                    lay.put(base[0] + hole[0], base[1] + hole[1], *net);
                    on_board.insert(*net);
                }
                for net in leads.iter().map(|(_, net)| *net).collect::<BTreeSet<_>>() {
                    lay.join(net);
                }
                lay.log.clear();
                if let Some(room) = room_at(tried, part.index, turn, base, first) {
                    rooms.push(room);
                }
                placed.push((part.index, turn, base, first));
                // Next, what shares most nets with what is laid.
                next = waiting.iter().copied().max_by_key(|other| {
                    let shared = parts[*other].turns[0]
                        .1
                        .iter()
                        .filter(|(_, net)| on_board.contains(net))
                        .count();
                    (shared, std::cmp::Reverse(*other))
                });
            }
            if failed {
                continue;
            }
            lay.used = lay.bounds();
            let cost = lay.links.len() as i32 * LINK
                + long(&lay.links)
                + lay.cuts as i32 * CUT
                + area(lay.used);
            if best.as_ref().is_none_or(|known| cost < known.0) {
                best = Some((cost, placed, lay));
            }
        }
        best
    }

    /// Lays the whole circuit out on stripboard: every part in holes,
    /// with the cuts and links that make it the circuit, on as small a
    /// board as it found. What it did.
    pub(crate) fn strip_all(
        &mut self,
        circuit: &Circuit,
        catalogue: &[Part],
    ) -> Result<Vec<String>, String> {
        if let Some(locked) = self.parts.iter().find(|placed| placed.locked) {
            return Err(format!(
                "{} is locked, and a layout on strips places everything anew: unlock it first",
                locked.key().map_or_else(String::new, |key| key.to_string())
            ));
        }
        if !self.tracks.is_empty() || !self.vias.is_empty() || !self.zones.is_empty() {
            return Err(
                "the board has tracks, vias or pours, which a stripboard has not: unroute it \
                 first"
                    .to_owned(),
            );
        }
        let mut changes = Vec::new();
        let all = devices(circuit);

        // What stands on a panel, or has leads that fit no holes, is off
        // the board on wires.
        let mut tried = self.clone();
        tried.strips = Some(Strips::new(200, 200));
        for index in 0..tried.parts.len() {
            let Some(footprint) = tried.footprint(&tried.parts[index].footprint).cloned() else {
                continue;
            };
            let kind = tried.parts[index]
                .reference
                .as_deref()
                .and_then(|reference| all.iter().find(|device| device.reference == reference))
                .map(|device| device.kind());
            let fits = (0..4).any(|turn| fits_holes(&footprint, turn * 90));
            let on_panel = footprint.panel.is_some() && kind != Some("led");
            if (on_panel || !fits) && (1..=6).contains(&footprint.pads.len()) {
                let wires = format!("WIRE-{}", footprint.pads.len());
                if footprint.name != wires {
                    changes.push(format!(
                        "{} is off the board, on wires: {wires} in place of {}",
                        tried.parts[index]
                            .key()
                            .map_or_else(String::new, |key| key.to_string()),
                        footprint.name
                    ));
                    tried.parts[index].footprint = wires;
                }
            }
        }

        // Each part's leads as holes from its first, each way it turns.
        let mut nets: BTreeMap<String, usize> = BTreeMap::new();
        let mut lone: BTreeMap<(usize, String), usize> = BTreeMap::new();
        let mut count = 0;
        let lone_count = |count: &mut usize| {
            *count += 1;
            *count
        };
        let mut parts: Vec<Laid> = Vec::new();
        let mut cannot = Vec::new();
        // Every part turned each way at once, to read where its leads
        // then are.
        let mut turned: Vec<Vec<PadAt>> = Vec::new();
        for turn in [0u16, 90, 180, 270] {
            let mut all_turned = tried.clone();
            for placed in &mut all_turned.parts {
                placed.at = Some([0, 0]);
                placed.rot = turn;
                placed.side = "front".to_owned();
            }
            turned.push(all_turned.pads(circuit, catalogue));
        }
        for index in 0..tried.parts.len() {
            let Some(name) = tried.parts[index].key().map(|key| key.to_string()) else {
                continue;
            };
            let mut turns: Vec<Turned> = Vec::new();
            for (turn, all_pads) in [0u16, 90, 180, 270].into_iter().zip(&turned) {
                let pads: Vec<&PadAt> = all_pads.iter().filter(|pad| pad.of == name).collect();
                let Some(first) = pads.first() else {
                    continue;
                };
                let mut leads = Vec::new();
                let mut fits = true;
                for pad in &pads {
                    let (dx, dy) = (pad.at[0] - first.at[0], pad.at[1] - first.at[1]);
                    let hole = [
                        (dx + PITCH / 2).div_euclid(PITCH),
                        (dy + PITCH / 2).div_euclid(PITCH),
                    ];
                    fits &= (dx - hole[0] * PITCH).abs() <= SLACK
                        && (dy - hole[1] * PITCH).abs() <= SLACK;
                    let net = match &pad.net {
                        Some(net) => {
                            let next = nets.len();
                            *nets.entry(net.clone()).or_insert(next)
                        }
                        None => {
                            // A lead on nothing is a net of its own, the
                            // same whichever way the part is turned.
                            lone.entry((index, pad.pad.clone()))
                                .or_insert(1_000_000 + lone_count(&mut count))
                                .to_owned()
                        }
                    };
                    leads.push((hole, net));
                }
                if fits && !turns.iter().any(|(_, known, _)| *known == leads) {
                    turns.push((turn, leads, first.at));
                }
            }
            if turns.is_empty() {
                cannot.push(name);
            } else {
                parts.push(Laid { index, turns });
            }
        }
        if parts.is_empty() {
            return Err("nothing on the board has leads that fit a stripboard's holes".to_owned());
        }

        // Where to start from: each part in turn, or, of a circuit with
        // more than `STARTS` of them, the ones joined to most others;
        // fewer the larger it is, so that the work stays what `STARTS`
        // layouts of `STARTS` parts are.
        let mut starts: Vec<usize> = (0..parts.len()).collect();
        let most = (STARTS * STARTS / parts.len().max(1)).clamp(1, STARTS);
        if starts.len() > most {
            let joined = |which: usize| -> usize {
                let nets: BTreeSet<usize> = parts[which].turns[0]
                    .1
                    .iter()
                    .map(|(_, net)| *net)
                    .collect();
                parts
                    .iter()
                    .enumerate()
                    .filter(|(other, part)| {
                        *other != which && part.turns[0].1.iter().any(|(_, net)| nets.contains(net))
                    })
                    .count()
            };
            let mut by_joined: Vec<(usize, usize)> = starts
                .iter()
                .map(|which| (joined(*which), *which))
                .collect();
            by_joined.sort_by_key(|(joined, which)| (std::cmp::Reverse(*joined), *which));
            starts = by_joined[..most].iter().map(|(_, which)| *which).collect();
            starts.sort_unstable();
        }
        // It is worked out on the largest board a stripboard may be,
        // from its middle: nothing but that limit is in a layout's way.
        let Some((_, placed, lay)) = Self::strips_laid(&tried, &parts, &starts, MOST, MOST) else {
            return Err(format!(
                "no layout on strips was found: something of the circuit found no holes where \
                 its leads could be joined to the rest by strips and upright links, within \
                 {MOST} holes by {MOST}, the largest a stripboard is here. Lay it out by hand \
                 (`strips`, `place` with a hole, `cut`, `link`), or on a printed board"
            ));
        };

        // Onto a board no larger than what is used.
        let [left, top, right, bottom] = lay.used.expect("something was laid");
        let hole = |c: i32, r: i32| -> Hole { [(c - left + 1) as u16, (r - top + 1) as u16] };
        let mut strips = Strips::new(
            (right - left + 1).max(2) as u16,
            (bottom - top + 1).max(2) as u16,
        );
        for r in top..=bottom {
            for c in left..=right {
                if lay.get(c, r) == In::Cut {
                    strips.cuts.push(hole(c, r));
                }
            }
        }
        for link in &lay.links {
            strips
                .links
                .push([hole(link[0][0], link[0][1]), hole(link[1][0], link[1][1])]);
        }
        strips.links.sort();
        for placed in &mut tried.parts {
            placed.at = None;
        }
        for (index, turn, base, first) in &placed {
            let at = Strips::at(hole(base[0], base[1]));
            let part = &mut tried.parts[*index];
            part.rot = *turn;
            part.side = "front".to_owned();
            // Where its middle is, with its first lead in its hole.
            part.at = Some([at[0] - first[0], at[1] - first[1]]);
        }
        tried.outline = strips.outline();
        tried.enclosure = None;
        changes.push(format!(
            "{} thing{} laid out on a stripboard of {} holes by {}, with {} cut{} and {} link{}",
            placed.len(),
            if placed.len() == 1 { " is" } else { "s are" },
            strips.across,
            strips.down,
            strips.cuts.len(),
            if strips.cuts.len() == 1 { "" } else { "s" },
            strips.links.len(),
            if strips.links.len() == 1 { "" } else { "s" }
        ));
        if starts.len() < parts.len() {
            changes.push(format!(
                "the layout was started from {} of its {} things, the ones joined to most \
                 others, and the cheapest kept: a budget of ours, so another start might give \
                 a smaller board",
                starts.len(),
                parts.len()
            ));
        }
        if !cannot.is_empty() {
            changes.push(format!(
                "{} {} leads that fit no holes and no place: give {} a footprint that does",
                cannot.join(", "),
                if cannot.len() == 1 { "has" } else { "have" },
                if cannot.len() == 1 { "it" } else { "them" }
            ));
        }
        tried.strips = Some(strips);
        if *self == tried {
            return Ok(Vec::new());
        }
        *self = tried;
        Ok(changes)
    }
}

/// Whether a footprint's leads fit holes when it is turned so.
fn fits_holes(footprint: &super::Footprint, turn: u16) -> bool {
    let Some(first) = footprint.pads.first() else {
        return false;
    };
    footprint.pads.iter().all(|pad| {
        let (dx, dy) = (pad.at[0] - first.at[0], pad.at[1] - first.at[1]);
        let (dx, dy) = if turn % 180 == 90 { (dy, dx) } else { (dx, dy) };
        let off = |value: i32| (value - (value + PITCH / 2).div_euclid(PITCH) * PITCH).abs();
        off(dx) <= SLACK && off(dy) <= SLACK
    })
}

/// The room a part would take with its first lead in a hole of the
/// working grid.
fn room_at(board: &Board, index: usize, turn: u16, base: [i32; 2], first: Point) -> Option<Room> {
    let mut placed = board.parts[index].clone();
    placed.rot = turn;
    placed.side = "front".to_owned();
    placed.at = Some([
        base[0] * PITCH + PITCH / 2 - first[0],
        base[1] * PITCH + PITCH / 2 - first[1],
    ]);
    board.room_in(&placed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strip_joins_its_holes_between_cuts_and_a_link_joins_strips() {
        let mut strips = Strips::new(10, 4);
        assert_eq!(Strips::at([1, 1]), [1270, 1270]);
        assert_eq!(strips.hole_of([1270 + 250, 1270 - 250]), Some([1, 1]));
        assert_eq!(strips.hole_of([2540, 1270]), None);
        assert_eq!(strips.hole_of([26_670, 1270]), None);
        assert_eq!(strips.outline()[2], [25_400, 10_160]);
        // One strip is one conductor; another strip is another.
        assert_eq!(strips.conductor([1, 2]), strips.conductor([10, 2]));
        assert_ne!(strips.conductor([1, 2]), strips.conductor([1, 3]));
        // A cut parts it, and is on neither side.
        strips.cuts.push([5, 2]);
        assert_ne!(strips.conductor([4, 2]), strips.conductor([6, 2]));
        assert_eq!(strips.conductor([5, 2]), None);
        assert_eq!(strips.conductor([1, 2]), strips.conductor([4, 2]));
        // A link joins two strips, and through them a third.
        strips.links.push([[2, 2], [2, 4]]);
        strips.links.push([[9, 4], [9, 1]]);
        assert_eq!(strips.conductor([1, 2]), strips.conductor([10, 1]));
        assert_ne!(strips.conductor([6, 2]), strips.conductor([10, 1]));
        // Strips running down are the same, turned.
        let mut down = Strips::new(4, 10);
        down.run = "down".to_owned();
        down.cuts.push([2, 5]);
        assert_eq!(down.conductor([3, 1]), down.conductor([3, 10]));
        assert_ne!(down.conductor([2, 4]), down.conductor([2, 6]));
        assert_ne!(down.conductor([1, 1]), down.conductor([2, 1]));
    }
}
