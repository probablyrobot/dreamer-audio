//! A pour as it is made: what is painted for it in the maker's files,
//! and the same worked out on a grid, so that the check can say which
//! copper of its net a pour reaches once it is held back from
//! everything else. The files and the grid are made from one list of
//! what is painted, so they cannot differ in what they hold a pour back
//! from.

use std::collections::BTreeSet;

use super::fab::Drilled;
use super::rules::{Copper, Hardware};
use super::{Board, Point};
use crate::circuit::Circuit;
use crate::parts::Part;
use crate::results::OperatingPoint;

type P = [f64; 2];

/// One thing painted for the pours of a layer, in order: what is
/// painted later lies over what was painted before.
pub(super) enum Paint {
    /// The whole area of a pour, of the zone so many from the first.
    Pour(usize, Vec<P>),
    /// Copper taken away inside corners.
    Region(Vec<P>),
    /// Copper taken away in a circle so far across.
    Flash(P, f64),
    /// Copper taken away along a line, so far across.
    Stroke(P, P, f64),
}

/// A piece of copper's shape taken away, grown by so much.
fn without(paints: &mut Vec<Paint>, copper: &Copper, grown: f64) {
    let across = 2.0 * (copper.r + grown);
    match copper.core.as_slice() {
        [one] => paints.push(Paint::Flash(*one, across)),
        [a, b] => paints.push(Paint::Stroke(*a, *b, across)),
        corners => {
            paints.push(Paint::Region(corners.to_vec()));
            if across > 0.0 {
                for index in 0..corners.len() {
                    paints.push(Paint::Stroke(
                        corners[index],
                        corners[(index + 1) % corners.len()],
                        across,
                    ));
                }
            }
        }
    }
}

/// The rectangle points fit in, grown by so much: left, top, right,
/// bottom.
fn about(points: &[P], grown: f64) -> [f64; 4] {
    let mut bounds = [f64::INFINITY, f64::INFINITY, -f64::INFINITY, -f64::INFINITY];
    for p in points {
        bounds = [
            bounds[0].min(p[0] - grown),
            bounds[1].min(p[1] - grown),
            bounds[2].max(p[0] + grown),
            bounds[3].max(p[1] + grown),
        ];
    }
    bounds
}

fn meet(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// What a layer's pours join of their nets, as they are made.
pub(super) struct Layer {
    /// The layer's bit, from the front.
    pub bit: u8,
    /// For each cell, the zone whose copper is there and the piece of
    /// it: nothing where there is none, or where the copper is a sliver
    /// narrower than the least track.
    piece: Vec<u32>,
    /// The zone each piece is of.
    zone_of: Vec<usize>,
}

/// The pours of a board as they are made, on a grid.
pub struct Poured {
    /// How far across a cell is.
    pub cell: f64,
    left: f64,
    top: f64,
    wide: usize,
    tall: usize,
    layers: Vec<Layer>,
}

/// The most cells a grid has: a larger board has larger cells.
const MOST_CELLS: f64 = 3.0e6;
/// A cell is a tenth of a millimetre across where the board is small
/// enough for that.
const CELL: f64 = 100.0;

impl Poured {
    /// The pieces of a zone's pour that a shape of its net touches on
    /// the zone's layer: those with a cell whose middle the shape
    /// holds. The shape is said by the rectangle it fits in and by
    /// whether it holds a point.
    pub(super) fn touched(
        &self,
        zone: usize,
        bounds: [f64; 4],
        holds: impl Fn(P) -> bool,
    ) -> BTreeSet<u32> {
        let mut found = BTreeSet::new();
        let column = |x: f64| ((x - self.left) / self.cell).floor().max(0.0) as usize;
        let row = |y: f64| ((y - self.top) / self.cell).floor().max(0.0) as usize;
        for layer in &self.layers {
            for y in row(bounds[1])..=row(bounds[3]).min(self.tall.saturating_sub(1)) {
                for x in column(bounds[0])..=column(bounds[2]).min(self.wide.saturating_sub(1)) {
                    let piece = layer.piece[y * self.wide + x];
                    if piece != 0
                        && layer.zone_of[piece as usize] == zone
                        && !found.contains(&piece)
                        && holds(self.middle(x, y))
                    {
                        found.insert(piece);
                    }
                }
            }
        }
        found
    }

    fn middle(&self, x: usize, y: usize) -> P {
        [
            self.left + (x as f64 + 0.5) * self.cell,
            self.top + (y as f64 + 0.5) * self.cell,
        ]
    }

    /// How many pieces a zone's pour is in.
    pub fn pieces_of(&self, zone: usize) -> usize {
        self.layers
            .iter()
            .flat_map(|layer| layer.zone_of.iter().skip(1))
            .filter(|of| **of == zone)
            .count()
    }

    /// Whether there is copper of a pour at a point of a layer.
    pub fn at(&self, bit: u8, p: P) -> bool {
        let (x, y) = (
            (p[0] - self.left) / self.cell,
            (p[1] - self.top) / self.cell,
        );
        if x < 0.0 || y < 0.0 || x >= self.wide as f64 || y >= self.tall as f64 {
            return false;
        }
        self.layers
            .iter()
            .filter(|layer| layer.bit == bit)
            .any(|layer| layer.piece[y as usize * self.wide + x as usize] != 0)
    }
}

impl Board {
    /// What is painted for the pours of a layer, in order. Each pour is
    /// its whole area, with copper then taken away: about the pours of
    /// other nets already on the layer, along the board's edge, about
    /// its holes, about every other net's copper, about the parts' own
    /// metal, and in the keep-outs that take no pour; by the rules, and
    /// by what the voltage asks where that is known and more.
    ///
    /// What is taken away for one pour is taken from every pour painted
    /// before it too, where it reaches one: two pours of different nets
    /// that meet are so held apart, and the earlier can lose more than
    /// it need. The grid says what is left joined.
    pub(super) fn pour_paint(
        &self,
        circuit: &Circuit,
        rest: Option<&OperatingPoint>,
        index: usize,
        copper: &[Copper],
        hardware: &[Hardware],
        holes: &[Drilled],
    ) -> Vec<Paint> {
        let layers = self.layer_names();
        let Some(layer) = layers.get(index) else {
            return Vec::new();
        };
        let bit = 1u8 << index;
        let rules = self.rules.set();
        let outline: Vec<P> = self
            .outline
            .iter()
            .map(|point| [f64::from(point[0]), f64::from(point[1])])
            .collect();
        let mut paints = Vec::new();
        for (z, zone) in self.zones.iter().enumerate() {
            if &zone.layer != layer {
                continue;
            }
            let corners: Vec<P> = zone
                .outline
                .iter()
                .map(|point| [f64::from(point[0]), f64::from(point[1])])
                .collect();
            let reach = about(&corners, 0.0);
            // Only what can touch this pour is taken away for it.
            let near = |points: &[P], grown: f64| meet(about(points, grown), reach);
            // The pours of other nets already here give way to it, by
            // what the voltage between the two asks.
            if let Some(apart) = self.zones[..z]
                .iter()
                .filter(|other| other.layer == zone.layer && other.net != zone.net)
                .map(|other| self.pour_from_net(circuit, rest, zone, Some(&other.net)).0)
                .max()
            {
                paints.push(Paint::Region(corners.clone()));
                for at in 0..corners.len() {
                    paints.push(Paint::Stroke(
                        corners[at],
                        corners[(at + 1) % corners.len()],
                        2.0 * f64::from(apart),
                    ));
                }
            }
            paints.push(Paint::Pour(z, corners));
            let from_ground = self.pour_from_ground(circuit, rest, zone);
            let edge = f64::from(rules.edge.max(from_ground));
            for at in 0..outline.len() {
                let (a, b) = (outline[at], outline[(at + 1) % outline.len()]);
                if near(&[a, b], edge) {
                    paints.push(Paint::Stroke(a, b, 2.0 * edge));
                }
            }
            // A hole of the board's own keeps what it says clear,
            // plated or not: it has no copper for the pour to be cut
            // back from. A screw fills the hole and what it keeps
            // clear.
            let own = |at: Point| self.holes.iter().find(|hole| hole.at == at);
            for hole in holes {
                let back = match own(hole.at) {
                    Some(own) => own.keeps(rules.edge).max(if from_ground > 0 {
                        own.clear + from_ground
                    } else {
                        0
                    }),
                    None if !hole.plated => rules.edge,
                    None => continue,
                };
                let (at, across) = (
                    [f64::from(hole.at[0]), f64::from(hole.at[1])],
                    f64::from(hole.drill + 2 * back),
                );
                if near(&[at], across / 2.0) {
                    paints.push(Paint::Flash(at, across));
                }
            }
            for piece in copper {
                if piece.layers & bit != 0 && piece.net.as_deref() != Some(zone.net.as_str()) {
                    let (back, _) = self.pour_from_net(circuit, rest, zone, piece.net.as_deref());
                    if near(&piece.core, piece.r + f64::from(back)) {
                        without(&mut paints, piece, f64::from(back));
                    }
                }
            }
            // A part's own metal that is no pad of a net.
            for metal in hardware {
                if metal.shape.layers & bit != 0
                    && let Some((back, _)) = self.pour_from_hardware(circuit, rest, zone, metal)
                    && near(&metal.shape.core, metal.shape.r + f64::from(back))
                {
                    without(&mut paints, &metal.shape, f64::from(back));
                }
            }
            // And out of what is kept free of pours.
            for keepout in self.keepouts.iter().filter(|keepout| keepout.no_pour) {
                let [l, t, r, b] = keepout.area.map(f64::from);
                paints.push(Paint::Region(vec![[l, t], [r, t], [r, b], [l, b]]));
            }
        }
        paints
    }

    /// The pours as they are made, on a grid over the board: for each
    /// layer what is painted is painted cell by cell, and what is left
    /// of each pour is told into its pieces. A neck or a sliver
    /// narrower than the rules' least track is taken as no copper at
    /// all, as a maker's tools take it. None for a board with no pour
    /// or no outline.
    pub fn poured(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        rest: Option<&OperatingPoint>,
    ) -> Option<Poured> {
        if self.zones.is_empty() || self.outline.len() < 3 {
            return None;
        }
        let [left, top, right, bottom] = self.extent()?.map(f64::from);
        let area = (right - left) * (bottom - top);
        if area <= 0.0 {
            return None;
        }
        let cell = CELL.max((area / MOST_CELLS).sqrt());
        let (wide, tall) = (
            ((right - left) / cell).ceil() as usize,
            ((bottom - top) / cell).ceil() as usize,
        );
        let mut poured = Poured {
            cell,
            left,
            top,
            wide,
            tall,
            layers: Vec::new(),
        };
        let copper = self.copper(circuit, catalogue);
        let hardware = self.hardware(circuit, catalogue, &copper);
        let holes = self.drilled(circuit, catalogue);
        let outline: Vec<P> = self
            .outline
            .iter()
            .map(|point| [f64::from(point[0]), f64::from(point[1])])
            .collect();
        // Off the board there is no copper.
        let mut on_board = vec![false; wide * tall];
        fill(&poured, &outline, |at| on_board[at] = true);
        let neck = f64::from(self.rules.set().track);
        for index in 0..self.layer_names().len() {
            let paints = self.pour_paint(circuit, rest, index, &copper, &hardware, &holes);
            if paints.is_empty() {
                continue;
            }
            // The zone whose copper is at each cell, from one.
            let mut owner = vec![0u32; wide * tall];
            for paint in &paints {
                match paint {
                    Paint::Pour(zone, corners) => {
                        let zone = *zone as u32 + 1;
                        fill(&poured, corners, |at| {
                            if on_board[at] {
                                owner[at] = zone;
                            }
                        });
                    }
                    Paint::Region(corners) => fill(&poured, corners, |at| owner[at] = 0),
                    Paint::Flash(at, across) => {
                        line(&poured, *at, *at, across / 2.0, |at| owner[at] = 0);
                    }
                    Paint::Stroke(a, b, across) => {
                        line(&poured, *a, *b, across / 2.0, |at| owner[at] = 0);
                    }
                }
            }
            let (piece, zone_of) = pieces(&owner, wide, tall, neck / cell);
            poured.layers.push(Layer {
                bit: 1u8 << index,
                piece,
                zone_of,
            });
        }
        Some(poured)
    }
}

/// Every cell whose middle is inside corners.
fn fill(grid: &Poured, corners: &[P], mut each: impl FnMut(usize)) {
    if corners.len() < 3 {
        return;
    }
    let bounds = about(corners, 0.0);
    let first = ((bounds[1] - grid.top) / grid.cell - 0.5).ceil().max(0.0) as usize;
    let mut crossings = Vec::new();
    for y in first..grid.tall {
        let middle = grid.top + (y as f64 + 0.5) * grid.cell;
        if middle > bounds[3] {
            break;
        }
        crossings.clear();
        for at in 0..corners.len() {
            let (a, b) = (corners[at], corners[(at + 1) % corners.len()]);
            if (a[1] <= middle) != (b[1] <= middle) {
                crossings.push(a[0] + (middle - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
            }
        }
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.as_chunks::<2>().0 {
            // The cells whose middles are from one crossing to the next.
            let from = ((pair[0] - grid.left) / grid.cell - 0.5).ceil().max(0.0) as usize;
            let to = ((pair[1] - grid.left) / grid.cell - 0.5).floor();
            if to < 0.0 {
                continue;
            }
            for x in from..=(to as usize).min(grid.wide.saturating_sub(1)) {
                each(y * grid.wide + x);
            }
        }
    }
}

/// Every cell whose middle is nearer a line than so far; a line of no
/// length is a circle.
fn line(grid: &Poured, a: P, b: P, reach: f64, mut each: impl FnMut(usize)) {
    if reach <= 0.0 {
        return;
    }
    let bounds = about(&[a, b], reach);
    let cells = |low: f64, high: f64, origin: f64, count: usize| {
        let from = ((low - origin) / grid.cell - 0.5).ceil().max(0.0) as usize;
        let to = ((high - origin) / grid.cell - 0.5).floor();
        (
            from,
            if to < 0.0 {
                None
            } else {
                Some((to as usize).min(count.saturating_sub(1)))
            },
        )
    };
    let (x0, Some(x1)) = cells(bounds[0], bounds[2], grid.left, grid.wide) else {
        return;
    };
    let (y0, Some(y1)) = cells(bounds[1], bounds[3], grid.top, grid.tall) else {
        return;
    };
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dy * dy;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let p = grid.middle(x, y);
            let along = if length > 0.0 {
                (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (nx, ny) = (a[0] + along * dx - p[0], a[1] + along * dy - p[1]);
            if nx * nx + ny * ny < reach * reach {
                each(y * grid.wide + x);
            }
        }
    }
}

/// The pieces the copper of each zone is in, with necks and slivers
/// narrower than so many cells left out: each cell's piece, from one,
/// and the zone each piece is of (the first is of none).
fn pieces(owner: &[u32], wide: usize, tall: usize, neck: f64) -> (Vec<u32>, Vec<usize>) {
    // How far each cell of copper is from the nearest cell that is not
    // its zone's, in thirds of a cell: two passes, a step beside
    // counting three and a step cornerwise four.
    const FAR: u32 = u32::MAX / 2;
    let mut away = vec![FAR; wide * tall];
    let other = |at: usize, dx: isize, dy: isize| -> Option<usize> {
        let (nx, ny) = ((at % wide) as isize + dx, (at / wide) as isize + dy);
        (nx >= 0 && ny >= 0 && (nx as usize) < wide && (ny as usize) < tall)
            .then(|| (ny as usize) * wide + nx as usize)
    };
    let pass = |away: &mut Vec<u32>, forward: bool| {
        let steps: [(isize, isize, u32); 4] = if forward {
            [(-1, 0, 3), (0, -1, 3), (-1, -1, 4), (1, -1, 4)]
        } else {
            [(1, 0, 3), (0, 1, 3), (1, 1, 4), (-1, 1, 4)]
        };
        let order: Box<dyn Iterator<Item = usize>> = if forward {
            Box::new(0..wide * tall)
        } else {
            Box::new((0..wide * tall).rev())
        };
        for at in order {
            if owner[at] == 0 {
                away[at] = 0;
                continue;
            }
            let mut least = away[at];
            for (dx, dy, cost) in steps {
                least = least.min(match other(at, dx, dy) {
                    // The grid's edge is the board's, or past it.
                    None => cost,
                    Some(next) if owner[next] != owner[at] => cost,
                    Some(next) => away[next].saturating_add(cost),
                });
            }
            away[at] = least;
        }
    };
    pass(&mut away, true);
    pass(&mut away, false);
    // A cell is in the body of its pour where a circle as wide as the
    // least track fits about it: its middle is half a cell nearer the
    // copper's edge than the middle of the nearest cell without.
    let body = |at: usize| f64::from(away[at]) / 3.0 - 0.5 >= neck / 2.0 - 0.25;
    let mut piece = vec![0u32; wide * tall];
    let mut zone_of = vec![usize::MAX];
    let mut stack = Vec::new();
    for start in 0..wide * tall {
        if owner[start] == 0 || piece[start] != 0 || !body(start) {
            continue;
        }
        let this = zone_of.len() as u32;
        zone_of.push(owner[start] as usize - 1);
        piece[start] = this;
        stack.push(start);
        while let Some(at) = stack.pop() {
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(next) = other(at, dx, dy)
                    && owner[next] == owner[at]
                    && piece[next] == 0
                    && body(next)
                {
                    piece[next] = this;
                    stack.push(next);
                }
            }
        }
    }
    // The rest of each pour's copper is the rim of the body nearest it:
    // grown back out, as far as the body was taken in.
    let rim = (neck / 2.0).ceil() as usize + 1;
    let mut edge: Vec<usize> = (0..wide * tall).filter(|at| piece[*at] != 0).collect();
    for _ in 0..rim {
        let mut next_edge = Vec::new();
        for at in edge {
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(next) = other(at, dx, dy)
                    && owner[next] == owner[at]
                    && piece[next] == 0
                {
                    piece[next] = piece[at];
                    next_edge.push(next);
                }
            }
        }
        edge = next_edge;
    }
    (piece, zone_of)
}
