//! The enclosure as solids: the box with its walls' real thickness and
//! every hole through them, its lid, what is on its panels and the board
//! inside, as triangles in the box's own space (across, from the back,
//! down from the face), in micrometres.
//!
//! The shaded view, the picture and the files written for a workshop
//! are all this one model. The box and its lid are closed surfaces, so
//! that a program that reads them can count their holes; what is on the
//! panels is drawn as simple solids for the look of the thing, at sizes
//! that are nobody's drawing and are not checked against anything.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::board::Board;

use super::hardware::{LIFT, Rings, circle};
use super::{BOARD_THICK, Enclosure, Item, Shape, enclosure_named};

pub type Point = [i32; 3];

/// One solid: a closed surface of triangles, wound so that each one's
/// front is outside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Solid {
    /// `body`, `lid`, or what it is of: `RV1`, `board`.
    pub name: String,
    /// What kind of thing, for whoever colours it: `wall`, `lid`,
    /// `boss`, `screw`, `board`, `knob`, `nut`, `metal`, `plastic`,
    /// `glass`, `lamp`, `iron`.
    pub role: &'static str,
    /// The thing of the circuit or the panel it belongs to, where it is
    /// one that can be picked.
    pub what: Option<String>,
    /// Which panel's outside it is on, if it is.
    pub panel: Option<String>,
    /// How it is finished, where its thing says and it is the piece of
    /// it that takes a finish.
    pub finish: Option<super::Finish>,
    pub points: Vec<Point>,
    pub triangles: Vec<[u32; 3]>,
}

/// The whole model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// Across, from back to front, and high.
    pub size: [i32; 3],
    pub solids: Vec<Solid>,
    /// Holes that could not be cut, each with its reason.
    pub left_out: Vec<String>,
    /// The colour of the box, where its artwork says one.
    pub colour: Option<[u8; 3]>,
    /// How much the box shines, where that is said.
    pub gloss: Option<String>,
    /// The artwork, a picture for each panel that has any.
    pub art: Vec<Patch>,
}

/// A panel's artwork where it lies on the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    pub panel: String,
    /// The panel's corners as it is seen from outside: top left, top
    /// right, bottom right, bottom left.
    pub corners: [Point; 4],
    /// The panel's size, across and down.
    pub size: [i32; 2],
    /// The picture, the size of the panel, clear where nothing is drawn.
    pub svg: String,
}

/// How far over its panel a picture lies, to be the nearer of the two.
const OVER: i32 = 40;

struct Mesh {
    points: Vec<Point>,
    index: BTreeMap<Point, u32>,
    triangles: Vec<[u32; 3]>,
}

impl Mesh {
    fn new() -> Self {
        Self {
            points: Vec::new(),
            index: BTreeMap::new(),
            triangles: Vec::new(),
        }
    }

    fn point(&mut self, point: Point) -> u32 {
        if let Some(found) = self.index.get(&point) {
            return *found;
        }
        let at = u32::try_from(self.points.len()).unwrap_or(u32::MAX);
        self.points.push(point);
        self.index.insert(point, at);
        at
    }

    fn triangle(&mut self, a: Point, b: Point, c: Point, flip: bool) {
        let (a, b, c) = (self.point(a), self.point(b), self.point(c));
        if a == b || b == c || a == c {
            return;
        }
        self.triangles
            .push(if flip { [a, c, b] } else { [a, b, c] });
    }

    /// Six times its volume, which is positive when its triangles face
    /// out.
    fn volume6(&self) -> i128 {
        self.triangles
            .iter()
            .map(|[a, b, c]| {
                let p = |index: &u32| self.points[*index as usize].map(i128::from);
                let (a, b, c) = (p(a), p(b), p(c));
                a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0])
            })
            .sum()
    }

    fn done(
        mut self,
        name: &str,
        role: &'static str,
        what: Option<&str>,
        panel: Option<&str>,
        facing: bool,
    ) -> Solid {
        // A simple solid is made without minding which way round, and
        // turned here.
        if facing && self.volume6() < 0 {
            for triangle in &mut self.triangles {
                triangle.swap(1, 2);
            }
        }
        Solid {
            name: name.to_owned(),
            role,
            what: what.map(str::to_owned),
            panel: panel.map(str::to_owned),
            finish: None,
            points: self.points,
            triangles: self.triangles,
        }
    }
}

type Flat = [i64; 2];

fn cross(o: Flat, a: Flat, b: Flat) -> i64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn area2(ring: &[Flat]) -> i64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            a[0] * b[1] - a[1] * b[0]
        })
        .sum()
}

/// Whether the segments a-b and c-d meet anywhere but at an end they
/// share.
fn crossing(a: Flat, b: Flat, c: Flat, d: Flat) -> bool {
    if a == c || a == d || b == c || b == d {
        // Sharing an end, they meet elsewhere only if they overlap.
        let (shared, mine, theirs) = if a == c {
            (a, b, d)
        } else if a == d {
            (a, b, c)
        } else if b == c {
            (b, a, d)
        } else {
            (b, a, c)
        };
        if cross(shared, mine, theirs) != 0 {
            return false;
        }
        let dot = (mine[0] - shared[0]) * (theirs[0] - shared[0])
            + (mine[1] - shared[1]) * (theirs[1] - shared[1]);
        return dot > 0;
    }
    let (d1, d2) = (cross(c, d, a), cross(c, d, b));
    let (d3, d4) = (cross(a, b, c), cross(a, b, d));
    if ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0)) {
        return true;
    }
    let within = |p: Flat, q: Flat, r: Flat| {
        r[0] >= p[0].min(q[0])
            && r[0] <= p[0].max(q[0])
            && r[1] >= p[1].min(q[1])
            && r[1] <= p[1].max(q[1])
    };
    (d1 == 0 && within(c, d, a))
        || (d2 == 0 && within(c, d, b))
        || (d3 == 0 && within(a, b, c))
        || (d4 == 0 && within(a, b, d))
}

/// A polygon with holes as triangles of its own corners and no others,
/// so that two faces that share an edge share it exactly. `points` is
/// every corner; `outer` and each of `holes` name theirs in order, either
/// way round. The triangles come back anticlockwise.
fn triangulate(points: &[Flat], outer: &[usize], holes: &[Vec<usize>]) -> Vec<[usize; 3]> {
    let turned = |ring: &[usize], anticlockwise: bool| -> Vec<usize> {
        let flat: Vec<Flat> = ring.iter().map(|index| points[*index]).collect();
        if (area2(&flat) > 0) == anticlockwise {
            ring.to_vec()
        } else {
            ring.iter().rev().copied().collect()
        }
    };
    let mut ring = turned(outer, true);
    let mut waiting: Vec<Vec<usize>> = holes.iter().map(|hole| turned(hole, false)).collect();
    // The hole that reaches furthest right first: nothing is between it
    // and the outline on that side but holes already joined.
    waiting.sort_by_key(|hole| {
        std::cmp::Reverse(
            hole.iter()
                .map(|index| points[*index])
                .max()
                .unwrap_or([0, 0]),
        )
    });
    while !waiting.is_empty() {
        let hole = waiting.remove(0);
        let start = (0..hole.len())
            .max_by_key(|at| points[hole[*at]])
            .unwrap_or(0);
        let from = points[hole[start]];
        let mut nearest: Vec<usize> = (0..ring.len()).collect();
        nearest.sort_by_key(|at| {
            let to = points[ring[*at]];
            ((to[0] - from[0]).pow(2) + (to[1] - from[1]).pow(2), *at)
        });
        let seen = |at: usize| {
            let to = points[ring[at]];
            let count = ring.len();
            // Into the polygon from that corner, not out of it.
            let (before, after) = (
                points[ring[(at + count - 1) % count]],
                points[ring[(at + 1) % count]],
            );
            let inside = if cross(before, to, after) >= 0 {
                cross(to, after, from) > 0 && cross(before, to, from) > 0
            } else {
                cross(to, after, from) > 0 || cross(before, to, from) > 0
            };
            if !inside {
                return false;
            }
            let clear = |other: &[usize]| {
                (0..other.len()).all(|i| {
                    !crossing(
                        from,
                        to,
                        points[other[i]],
                        points[other[(i + 1) % other.len()]],
                    )
                })
            };
            clear(&ring) && clear(&hole) && waiting.iter().all(|other| clear(other))
        };
        let Some(at) = nearest.into_iter().find(|at| seen(*at)) else {
            continue;
        };
        let mut joined = Vec::with_capacity(ring.len() + hole.len() + 2);
        joined.extend_from_slice(&ring[..=at]);
        joined.extend((0..=hole.len()).map(|step| hole[(start + step) % hole.len()]));
        joined.extend_from_slice(&ring[at..]);
        ring = joined;
    }

    let mut triangles = Vec::with_capacity(ring.len());
    // How strict: at first an ear has nothing in it or on its edge;
    // then nothing in it; and at last a flat corner is taken as it is.
    let within = |p: Flat, a: Flat, b: Flat, c: Flat, edge: bool| {
        let (u, v, w) = (cross(a, b, p), cross(b, c, p), cross(c, a, p));
        if edge {
            u >= 0 && v >= 0 && w >= 0
        } else {
            u > 0 && v > 0 && w > 0
        }
    };
    let mut level = 0;
    while ring.len() > 3 {
        let count = ring.len();
        let ear = (0..count).find(|at| {
            let (a, b, c) = (
                points[ring[(at + count - 1) % count]],
                points[ring[*at]],
                points[ring[(at + 1) % count]],
            );
            let turn = cross(a, b, c);
            if level == 2 {
                return turn == 0;
            }
            turn > 0
                && !ring.iter().any(|other| {
                    let p = points[*other];
                    p != a && p != b && p != c && within(p, a, b, c, level == 0)
                })
        });
        match ear {
            Some(at) => {
                let (a, c) = (ring[(at + count - 1) % count], ring[(at + 1) % count]);
                if points[a] != points[ring[at]]
                    && points[c] != points[ring[at]]
                    && points[a] != points[c]
                {
                    triangles.push([a, ring[at], c]);
                }
                ring.remove(at);
                level = 0;
            }
            None if level < 2 => level += 1,
            None => break,
        }
    }
    if ring.len() == 3 {
        triangles.push([ring[0], ring[1], ring[2]]);
    }
    triangles
}

/// The two axes a face is flat in, and whether a triangle anticlockwise
/// in them faces along the third.
fn flat_axes(axis: usize) -> ([usize; 2], bool) {
    match axis {
        0 => ([1, 2], true),
        1 => ([0, 2], false),
        _ => ([0, 1], true),
    }
}

/// A sheet between two faces: `outer` and `inner` are the same outline
/// on each, corner for corner, and each hole is a ring on each, corner
/// for corner. With `edges` its rim is closed too.
fn sheet(
    mesh: &mut Mesh,
    axis: usize,
    outward: bool,
    outer: &[Point],
    inner: &[Point],
    holes: &[(Vec<Point>, Vec<Point>)],
    edges: bool,
) {
    let ([a, b], along) = flat_axes(axis);
    let flip = along != outward;
    let flat = |point: &Point| [i64::from(point[a]), i64::from(point[b])];
    for (side, turned) in [(0, flip), (1, !flip)] {
        let ring = |points: &[Point]| points.to_vec();
        let (outline, cut): (Vec<Point>, Vec<Vec<Point>>) = if side == 0 {
            (
                ring(outer),
                holes.iter().map(|(out, _)| out.clone()).collect(),
            )
        } else {
            (
                ring(inner),
                holes.iter().map(|(_, into)| into.clone()).collect(),
            )
        };
        let mut all: Vec<Point> = outline.clone();
        let outer_ring: Vec<usize> = (0..outline.len()).collect();
        let mut rings = Vec::new();
        for hole in &cut {
            rings.push((all.len()..all.len() + hole.len()).collect::<Vec<usize>>());
            all.extend_from_slice(hole);
        }
        let flats: Vec<Flat> = all.iter().map(flat).collect();
        for [p, q, r] in triangulate(&flats, &outer_ring, &rings) {
            mesh.triangle(all[p], all[q], all[r], turned);
        }
    }
    // Round a ring from the outer face to the inner one. A ring that is
    // anticlockwise has the sheet outside it: a hole's wall faces in to
    // the hole, and the rim faces out.
    let mut wall = |out: &[Point], into: &[Point], rim: bool| {
        let anticlockwise = area2(&out.iter().map(flat).collect::<Vec<Flat>>()) > 0;
        let turned = (anticlockwise == flip) != rim;
        for i in 0..out.len() {
            let j = (i + 1) % out.len();
            mesh.triangle(out[i], out[j], into[i], turned);
            mesh.triangle(out[j], into[j], into[i], turned);
        }
    };
    for (out, into) in holes {
        wall(out, into, false);
    }
    if edges {
        wall(outer, inner, true);
    }
}

/// A flat ring: an outline with one hole, as where a box is open.
fn opening(mesh: &mut Mesh, axis: usize, outward: bool, outer: &[Point], inner: &[Point]) {
    let ([a, b], along) = flat_axes(axis);
    let mut all = outer.to_vec();
    all.extend_from_slice(inner);
    let flats: Vec<Flat> = all
        .iter()
        .map(|point| [i64::from(point[a]), i64::from(point[b])])
        .collect();
    let outline: Vec<usize> = (0..outer.len()).collect();
    let hole: Vec<usize> = (outer.len()..all.len()).collect();
    for [p, q, r] in triangulate(&flats, &outline, &[hole]) {
        mesh.triangle(all[p], all[q], all[r], along != outward);
    }
}

impl Enclosure {
    /// Where a thing on a panel is in the box's space, at the panel's
    /// outside. None while the box has no size.
    pub fn spot(&self, item: &super::Item) -> Option<Point> {
        let size = self.shape.as_ref()?.size()?;
        Some(on_panel(&item.panel, size, item.at[0], item.at[1], 0))
    }
}

/// A panel's own place and a distance out from its outside, in the
/// box's space.
fn on_panel(panel: &str, [x, y, z]: [i32; 3], u: i32, v: i32, out: i32) -> Point {
    match panel {
        "top" => [u, v, -out],
        "bottom" => [x - u, v, z + out],
        "front" => [u, y + out, v],
        "back" => [x - u, -out, v],
        "left" => [-out, u, v],
        _ => [x + out, y - u, v],
    }
}

/// Which axis a panel faces along, and whether towards its far end.
fn facing(panel: &str) -> (usize, bool) {
    match panel {
        "top" => (2, false),
        "bottom" => (2, true),
        "back" => (1, false),
        "front" => (1, true),
        "left" => (0, false),
        _ => (0, true),
    }
}

/// How many sides a round hole of this width is drawn with.
fn sides_of(width: i32) -> usize {
    if width < 5_000 {
        12
    } else if width < 14_000 {
        24
    } else {
        36
    }
}

/// A circle about a place on a panel, as corners.
fn round(at: [i32; 2], width: i32, sides: usize) -> Vec<[i32; 2]> {
    let radius = f64::from(width) / 2.0;
    (0..sides)
        .map(|step| {
            let angle = std::f64::consts::TAU * step as f64 / sides as f64;
            [
                at[0] + (radius * angle.cos()).round() as i32,
                at[1] + (radius * angle.sin()).round() as i32,
            ]
        })
        .collect()
}

fn square(at: [i32; 2], [w, h]: [i32; 2]) -> Vec<[i32; 2]> {
    vec![
        [at[0] - w / 2, at[1] - h / 2],
        [at[0] + w / 2, at[1] - h / 2],
        [at[0] + w / 2, at[1] + h / 2],
        [at[0] - w / 2, at[1] + h / 2],
    ]
}

/// A prism standing on a panel: an outline on it, from one distance out
/// to another.
fn prism(panel: &str, size: [i32; 3], outline: &[[i32; 2]], from: i32, to: i32) -> Mesh {
    let mut mesh = Mesh::new();
    let near: Vec<Point> = outline
        .iter()
        .map(|[u, v]| on_panel(panel, size, *u, *v, from))
        .collect();
    let far: Vec<Point> = outline
        .iter()
        .map(|[u, v]| on_panel(panel, size, *u, *v, to))
        .collect();
    let (axis, outward) = facing(panel);
    // Which way round is put right by its volume when it is done.
    sheet(&mut mesh, axis, outward, &far, &near, &[], true);
    mesh
}

/// Rings stacked on a panel into one closed solid: each an outline on
/// the panel and how far out it is, corner for corner with the next. It
/// is closed flat across its first ring and its last. A ring may be
/// nearer the panel than the one before it, as where a thing has a
/// hollow in its top.
fn stack(panel: &str, size: [i32; 3], rings: &[(Vec<[i32; 2]>, i32)]) -> Mesh {
    let mut mesh = Mesh::new();
    let placed: Vec<Vec<Point>> = rings
        .iter()
        .map(|(outline, out)| {
            outline
                .iter()
                .map(|[u, v]| on_panel(panel, size, *u, *v, *out))
                .collect()
        })
        .collect();
    let flats = |outline: &[[i32; 2]]| -> Vec<Flat> {
        outline
            .iter()
            .map(|[u, v]| [i64::from(*u), i64::from(*v)])
            .collect()
    };
    let (Some((first, _)), Some((last, _))) = (rings.first(), rings.last()) else {
        return mesh;
    };
    // Which way round is put right as a whole by its volume when it is
    // done: here it only has to be the same all over.
    for (outline, points, under) in [
        (first, &placed[0], true),
        (last, &placed[placed.len() - 1], false),
    ] {
        let corners: Vec<usize> = (0..outline.len()).collect();
        for [p, q, r] in triangulate(&flats(outline), &corners, &[]) {
            mesh.triangle(points[p], points[q], points[r], under);
        }
    }
    let clockwise = area2(&flats(first)) < 0;
    for pair in placed.windows(2) {
        let (near, far) = (&pair[0], &pair[1]);
        for i in 0..near.len().min(far.len()) {
            let j = (i + 1) % near.len();
            mesh.triangle(near[i], near[j], far[j], clockwise);
            mesh.triangle(near[i], far[j], far[i], clockwise);
        }
    }
    mesh
}

/// The inside of the box at a depth: left, right, back, front.
struct Inside {
    /// Where the cavity begins and ends, down from the face.
    deep: [i32; 2],
    /// At its beginning and at its end.
    at: [[i32; 4]; 2],
}

impl Inside {
    fn bounds(&self, z: i32) -> [i32; 4] {
        let [from, to] = self.deep;
        let span = i64::from((to - from).max(1));
        let part = i64::from(z.clamp(from, to) - from);
        let mut found = [0; 4];
        for (index, slot) in found.iter_mut().enumerate() {
            let (a, b) = (i64::from(self.at[0][index]), i64::from(self.at[1][index]));
            *slot = (a + (b - a) * part / span) as i32;
        }
        found
    }
}

impl Enclosure {
    /// The enclosure as solids, with the board where it sits. `apart` is
    /// how far the lid is lifted off, for a view with the box open.
    pub fn model(&self, board: Option<&Board>, apart: i32) -> Option<Model> {
        let shape = self.shape.as_ref()?;
        let size @ [x, y, z] = shape.size()?;
        let wall = shape.thickness();
        let record = shape.record();
        let has = |panel: &str| shape.panels().contains(&panel);
        // A cast box's lid is its bottom, and a part of its own.
        let lidded = matches!(shape, Shape::Box { .. });
        let deep = match record {
            Some(record) => (record.floor + record.inside_height).min(z - 500),
            None if lidded => z - wall,
            None => z,
        };
        let in_body = |panel: &str| has(panel) && !(lidded && panel == "bottom");
        let inside = match record {
            Some(record) => {
                let rect = |[long, wide]: [i32; 2]| {
                    [
                        (x - wide) / 2,
                        (x + wide) / 2,
                        (y - long) / 2,
                        (y + long) / 2,
                    ]
                };
                Inside {
                    deep: [record.floor, deep],
                    at: [rect(record.inside_floor), rect(record.inside_rim)],
                }
            }
            None => {
                let rect = [
                    if in_body("left") { wall } else { 0 },
                    if in_body("right") { x - wall } else { x },
                    if in_body("back") { wall } else { 0 },
                    if in_body("front") { y - wall } else { y },
                ];
                Inside {
                    deep: [
                        if in_body("top") { wall } else { 0 },
                        if in_body("bottom") { deep - wall } else { deep },
                    ],
                    at: [rect, rect],
                }
            }
        };
        let mut left_out = Vec::new();
        let mut solids = Vec::new();

        // Where a place on a wall's outside is on its inside, straight
        // through; none where that is not on the inside's face.
        const EDGE: i32 = 300;
        let through = |panel: &str, point: Point| -> Option<Point> {
            let [px, py, pz] = point;
            let [from, to] = inside.deep;
            let within =
                |value: i32, low: i32, high: i32| value > low + EDGE && value < high - EDGE;
            match panel {
                "top" | "bottom" => {
                    let level = if panel == "top" { from } else { to };
                    let [l, r, b, f] = inside.bounds(level);
                    (within(px, l, r) && within(py, b, f)).then_some([px, py, level])
                }
                _ => {
                    let [l, r, b, f] = inside.bounds(pz);
                    if !within(pz, from, to) {
                        return None;
                    }
                    match panel {
                        "back" => within(px, l, r).then_some([px, b, pz]),
                        "front" => within(px, l, r).then_some([px, f, pz]),
                        "left" => within(py, b, f).then_some([l, py, pz]),
                        _ => within(py, b, f).then_some([r, py, pz]),
                    }
                }
            }
        };

        // Every hole of a panel, as a ring on the outside. Two that run
        // into each other cannot both be cut: the later one is left.
        let rings_of = |panel: &str, left_out: &mut Vec<String>| -> Vec<Vec<[i32; 2]>> {
            let mut rings: Vec<(Vec<[i32; 2]>, [i32; 4])> = Vec::new();
            let mut cut = |ring: Vec<[i32; 2]>, what: &str, left_out: &mut Vec<String>| {
                let us = || ring.iter().map(|point| point[0]);
                let vs = || ring.iter().map(|point| point[1]);
                let about = [
                    us().min().unwrap_or(0) - EDGE,
                    vs().min().unwrap_or(0) - EDGE,
                    us().max().unwrap_or(0) + EDGE,
                    vs().max().unwrap_or(0) + EDGE,
                ];
                if rings.iter().any(|(_, other)| {
                    about[0] < other[2]
                        && other[0] < about[2]
                        && about[1] < other[3]
                        && other[1] < about[3]
                }) {
                    left_out.push(format!(
                        "a hole of {what} on the {panel} runs into another, and is not cut"
                    ));
                    return;
                }
                rings.push((ring, about));
            };
            for item in self.items.iter().filter(|item| item.panel == panel) {
                for opening in item.openings() {
                    let ring = match opening.cut {
                        Some(cut) => square(opening.at, cut),
                        None if opening.drill > 0 => {
                            round(opening.at, opening.drill, sides_of(opening.drill))
                        }
                        None => continue,
                    };
                    cut(ring, &item.what, left_out);
                }
            }
            if lidded && panel == "bottom" {
                let width = self.lid_hole();
                for at in self.lid_screws() {
                    cut(round(at, width, sides_of(width)), "a lid screw", left_out);
                }
            }
            rings.into_iter().map(|(ring, _)| ring).collect()
        };

        // The body: the outside of each wall there is, its inside, the
        // holes through it, and a rim where a side is open.
        let mut body = Mesh::new();
        let body_size = [x, y, deep];
        for panel in super::PANELS {
            let (axis, outward) = facing(panel);
            let corners = |u: i32, v: i32| on_panel(panel, body_size, u, v, 0);
            let [w, h] = match panel {
                "top" | "bottom" => [x, y],
                "front" | "back" => [x, deep],
                _ => [y, deep],
            };
            let outer = [corners(0, 0), corners(w, 0), corners(w, h), corners(0, h)];
            // The inside's corner behind each of the outside's.
            let behind = |point: Point| -> Point {
                let [from, to] = inside.deep;
                let level = match panel {
                    "top" => from,
                    "bottom" => to,
                    _ if point[2] == 0 => from,
                    _ => to,
                };
                let [l, r, b, f] = inside.bounds(level);
                [
                    if point[0] == 0 { l } else { r },
                    if point[1] == 0 { b } else { f },
                    level,
                ]
            };
            let inner = outer.map(behind);
            if !in_body(panel) {
                opening(&mut body, axis, outward, &outer, &inner);
                continue;
            }
            let mut holes = Vec::new();
            for ring in rings_of(panel, &mut left_out) {
                let out: Vec<Point> = ring
                    .iter()
                    .map(|[u, v]| on_panel(panel, body_size, *u, *v, 0))
                    .collect();
                let into: Option<Vec<Point>> =
                    out.iter().map(|point| through(panel, *point)).collect();
                match into {
                    Some(into) => holes.push((out, into)),
                    None => left_out.push(format!(
                        "a hole on the {panel} is not over the inside of the box, and is not cut"
                    )),
                }
            }
            sheet(&mut body, axis, outward, &outer, &inner, &holes, false);
        }
        solids.push(body.done("body", "wall", None, None, false));

        // The lid of a cast box, with the holes of its screws.
        if lidded {
            let mut lid = Mesh::new();
            let lift = |point: Point| [point[0], point[1], point[2] + apart];
            let plate = |level: i32, u: i32, v: i32| lift([x - u, v, level]);
            let outline = |level: i32| {
                [
                    plate(level, 0, 0),
                    plate(level, x, 0),
                    plate(level, x, y),
                    plate(level, 0, y),
                ]
            };
            let holes: Vec<(Vec<Point>, Vec<Point>)> = rings_of("bottom", &mut left_out)
                .into_iter()
                .map(|ring| {
                    let at = |level: i32| ring.iter().map(|[u, v]| plate(level, *u, *v)).collect();
                    (at(z), at(deep))
                })
                .collect();
            sheet(&mut lid, 2, true, &outline(z), &outline(deep), &holes, true);
            solids.push(lid.done("lid", "lid", None, Some("bottom"), false));
            let lifted = [x, y, z + apart];
            for (index, at) in self.lid_screws().into_iter().enumerate() {
                let head = prism("bottom", lifted, &round(at, 6_000, 12), 0, 1_200);
                solids.push(head.done(&format!("screw {}", index + 1), "screw", None, None, true));
            }
        }

        // The bosses the lid's screws go into, in the corners.
        if let Some((record, [long, wide])) = record.and_then(|r| Some((r, r.boss()?))) {
            let (side, end) = (
                (x - record.inside_rim[1]) / 2,
                (y - record.inside_rim[0]) / 2,
            );
            let mut index = 0;
            for across in [side, x - side - wide] {
                for along in [end, y - end - long] {
                    index += 1;
                    let outline = [
                        [across, along],
                        [across + wide, along],
                        [across + wide, along + long],
                        [across, along + long],
                    ];
                    let boss = prism("top", size, &outline, -deep, -record.floor);
                    solids.push(boss.done(&format!("boss {index}"), "boss", None, None, true));
                }
            }
        }

        // The board, where it sits.
        if let Some(place) = &self.board {
            let extent = board
                .and_then(Board::extent)
                .map(|[l, t, r, b]| [r - l, b - t])
                .or_else(|| match shape {
                    Shape::Box { name } => enclosure_named(name).map(|known| known.board),
                    _ => None,
                });
            if let Some([w, h]) = extent {
                let from = inside.deep[0] + place.under;
                let outline = [
                    place.at,
                    [place.at[0] + w, place.at[1]],
                    [place.at[0] + w, place.at[1] + h],
                    [place.at[0], place.at[1] + h],
                ];
                let made = prism("top", size, &outline, -(from + BOARD_THICK), -from);
                solids.push(made.done("board", "board", None, None, true));
            }
        }

        // What is on the panels, for the look of it.
        for item in &self.items {
            if !has(&item.panel) {
                continue;
            }
            let lifted = if lidded && item.panel == "bottom" {
                [x, y, z + apart]
            } else {
                size
            };
            let face = face_of(item, wall);
            for (index, piece) in looks(item, wall).into_iter().enumerate() {
                let made = stack(&item.panel, lifted, &piece.rings);
                let mut made = made.done(
                    &item.what,
                    piece.role,
                    Some(&item.what),
                    Some(&item.panel),
                    true,
                );
                if face == Some(index) {
                    made.finish = item.look();
                }
                solids.push(made);
            }
        }
        let art = self
            .art_panels()
            .into_iter()
            .filter_map(|panel| {
                let [w, h] = shape.panel(panel)?;
                // The lid's goes with the lid.
                let out = OVER
                    + if lidded && panel == "bottom" {
                        apart
                    } else {
                        0
                    };
                Some(Patch {
                    panel: panel.to_owned(),
                    corners: [[0, 0], [w, 0], [w, h], [0, h]]
                        .map(|[u, v]| on_panel(panel, size, u, v, out)),
                    size: [w, h],
                    svg: self.art_layer(panel)?,
                })
            })
            .collect();
        let colour = self.artwork.colour.as_deref().and_then(|colour| {
            let part = |from: usize| u8::from_str_radix(colour.get(from..from + 2)?, 16).ok();
            Some([part(1)?, part(3)?, part(5)?])
        });
        Some(Model {
            size,
            solids,
            left_out,
            colour,
            gloss: self.gloss.clone(),
            art,
        })
    }
}

/// Which of a thing's pieces takes its finish: the one that stands
/// furthest out of its panel, the last of them where two reach as far.
/// The knob of a control, the lever of a switch, the lens of a lamp;
/// none for a thing of which nothing stands out. The screws beside a
/// thing are not it.
pub fn face_of(item: &Item, wall: i32) -> Option<usize> {
    let screws = heads(item).len();
    looks(item, wall)
        .iter()
        .enumerate()
        .skip(screws)
        .filter(|(_, piece)| piece.top() > 0)
        .max_by_key(|(index, piece)| (piece.top(), *index))
        .map(|(index, _)| index)
}

/// Where the heads of the screws beside a thing are. A control has
/// none: the hole beside it takes a tab of its own, not a screw.
fn heads(item: &Item) -> Vec<[i32; 2]> {
    match item.ears() {
        Some((places, _)) if item.kind != "control" => places.to_vec(),
        _ => Vec::new(),
    }
}

/// One piece of a thing on a panel: what kind of thing it is, for
/// whoever colours it, and its rings from the panel outwards (behind
/// the panel is less than nothing).
struct Piece {
    role: &'static str,
    rings: Rings,
}

impl Piece {
    /// How far out it stands.
    fn top(&self) -> i32 {
        self.rings.iter().map(|(_, out)| *out).max().unwrap_or(0)
    }
}

/// An outline carried straight from one distance out to another.
fn slab(role: &'static str, outline: Vec<[i32; 2]>, from: i32, to: i32) -> Piece {
    Piece {
        role,
        rings: vec![(outline.clone(), from), (outline, to)],
    }
}

/// A thing turned on a lathe: how wide it is at each distance out.
fn turned(role: &'static str, at: [i32; 2], sides: usize, profile: &[[i32; 2]]) -> Piece {
    Piece {
        role,
        rings: profile
            .iter()
            .map(|[across, out]| (circle(at, (*across).max(200), sides), *out))
            .collect(),
    }
}

/// How a thing on a panel is drawn: a few pieces, each rings stacked.
/// What is behind is the kind's own size; what stands out in front is
/// for the look only, and ours where the kind's record or a knob's
/// (`hardware.rs`) does not say it.
fn looks(item: &Item, wall: i32) -> Vec<Piece> {
    let at = item.at;
    let drill = item.drill();
    let [w, h] = item.footprint();
    let behind = item.reach(wall);
    let body = |role: &'static str, outline: Vec<[i32; 2]>| {
        (behind > wall + 500).then(|| slab(role, outline, -behind, -wall - 100))
    };
    // A washer under a hexagonal nut.
    let nut = |across: i32| {
        [
            slab("nut", round(at, across + 1_000, 24), 100, 500),
            slab("nut", round(at, across, 6), 500, 2_300),
        ]
    };
    // What lies round the hole outside is its kind's record's, where it
    // has one.
    let outside = item.outside();
    let lies = |otherwise: i32| match outside {
        Some(outside) if outside.round => round(at, outside.size[0], 24),
        Some(outside) => square(at, outside.size),
        None => round(at, otherwise, 24),
    };
    let mut parts: Vec<Piece> = Vec::new();
    // The heads of the screws beside it.
    if let Some((_, hole)) = item.ears() {
        for place in heads(item) {
            let head = hole + 2_500;
            parts.push(turned(
                "metal",
                place,
                12,
                &[[head, 100], [head, 1_400], [head * 6 / 10, 2_100]],
            ));
        }
    }
    match item.kind.as_str() {
        "control" => {
            parts.extend(body("metal", round(at, w, 24)));
            parts.extend(nut(11_000));
            // Its bush, as wide as its hole lets through, and its shaft
            // up into the knob.
            let shaft = item.shaft_of().map_or(6_000, |shaft| shaft.across);
            parts.push(turned(
                "metal",
                at,
                24,
                &[
                    [drill - 500, 100],
                    [drill - 500, LIFT - 500],
                    [shaft, LIFT - 500],
                    [shaft, LIFT + 1_000],
                ],
            ));
            let knob = item
                .fitted()
                .unwrap_or(&super::hardware::KNOBS[0])
                .rings(at);
            parts.push(Piece {
                role: "knob",
                rings: knob,
            });
        }
        "switch" => {
            parts.extend(body("metal", square(at, [w, h])));
            parts.extend(nut(9_000));
            parts.push(turned(
                "metal",
                at,
                16,
                &[[drill - 400, 100], [drill - 400, 4_300], [3_400, 4_800]],
            ));
            // A bat that leans up its panel, wider at its end.
            let lean = |up: i32| [at[0], at[1] - up];
            parts.push(Piece {
                role: "metal",
                rings: vec![
                    (circle(lean(0), 2_400, 16), 4_000),
                    (circle(lean(2_400), 3_300, 16), 12_600),
                    (circle(lean(2_600), 2_000, 16), 13_400),
                ],
            });
        }
        "jack" | "socket" => {
            parts.extend(body("plastic", square(at, [w, h])));
            parts.extend(nut(drill + 4_000));
            // Its bush, with the hole a plug goes into.
            let bush = drill - 400;
            parts.push(turned(
                "metal",
                at,
                24,
                &[
                    [bush, 100],
                    [bush, 3_300],
                    [bush * 7 / 10, 3_300],
                    [bush * 7 / 10, 800],
                ],
            ));
        }
        "footswitch" => {
            parts.extend(body("plastic", square(at, [w, h])));
            parts.push(slab("nut", lies(drill + 4_000), 100, 600));
            parts.push(slab("nut", round(at, drill + 3_600, 6), 600, 2_900));
            parts.push(turned(
                "metal",
                at,
                24,
                &[[drill - 400, 2_300], [drill - 400, 8_000]],
            ));
            parts.push(turned(
                "metal",
                at,
                24,
                &[
                    [9_000, 8_000],
                    [9_000, 12_600],
                    [7_800, 13_600],
                    [4_800, 14_000],
                ],
            ));
        }
        "lamp" => {
            parts.push(slab("metal", lies(drill + 2_500), 100, 700));
            parts.push(turned(
                "metal",
                at,
                16,
                &[[drill + 1_500, 700], [drill + 300, 2_000]],
            ));
            parts.push(turned(
                "lamp",
                at,
                16,
                &[
                    [5_000, 2_000],
                    [5_000, 4_000],
                    [4_000, 5_000],
                    [2_200, 5_500],
                ],
            ));
        }
        "tube_noval" | "tube_octal" => {
            parts.extend(body("plastic", round(at, w, 24)));
            let (across, tall) = if item.kind == "tube_noval" {
                (21_000, 50_000)
            } else {
                (32_000, 85_000)
            };
            parts.push(turned(
                "glass",
                at,
                24,
                &[
                    [across, 100],
                    [across, tall - across / 2],
                    [across * 8 / 10, tall - across / 6],
                    [across * 35 / 100, tall],
                ],
            ));
        }
        "transformer" => {
            if let Some([cw, ch]) = item.size {
                let across = cw + 16_000;
                parts.push(slab("iron", square(at, [across, ch + 30_000]), 100, 2_000));
                parts.push(slab(
                    "iron",
                    square(at, [across, ch - 12_000]),
                    2_000,
                    across,
                ));
            }
        }
        "mains" | "fuse" => {
            parts.extend(body("plastic", square(at, [w, h])));
            let front = item.cut().unwrap_or([drill + 4_000; 2]);
            parts.push(slab(
                "plastic",
                match outside {
                    Some(_) => lies(0),
                    None => square(at, [front[0] + 4_000, front[1] + 4_000]),
                },
                100,
                2_500,
            ));
        }
        "bond" | "mount" => {
            parts.push(slab("metal", lies(drill + 3_500), 100, 900));
            parts.push(slab("metal", round(at, drill + 3_500, 6), 900, 3_300));
        }
        "foot" => {
            let across = outside.map_or(13_000, |outside| outside.size[0]);
            parts.push(turned(
                "plastic",
                at,
                24,
                &[[across, 100], [across * 85 / 100, 4_000]],
            ));
        }
        _ => {}
    }
    parts
}

/// What is on the panels as the model has it, each solid named by its
/// thing, what it is and which of the thing's pieces: `RV1 knob 5`.
pub fn fitted(model: &Model) -> Vec<Solid> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    model
        .solids
        .iter()
        .filter_map(|solid| {
            let what = solid.what.as_deref()?;
            let nth = count.entry(what).or_default();
            *nth += 1;
            Some(Solid {
                name: format!("{what} {} {nth}", solid.role),
                ..solid.clone()
            })
        })
        .collect()
}

/// Several solids as one, each still closed by itself.
pub fn together(name: &str, solids: &[&Solid]) -> Solid {
    let mut all = Solid {
        name: name.to_owned(),
        role: "metal",
        what: None,
        panel: None,
        finish: None,
        points: Vec::new(),
        triangles: Vec::new(),
    };
    for solid in solids {
        let from = u32::try_from(all.points.len()).unwrap_or(u32::MAX);
        all.points.extend_from_slice(&solid.points);
        all.triangles.extend(
            solid
                .triangles
                .iter()
                .map(|triangle| triangle.map(|index| index + from)),
        );
    }
    all
}

fn mm(length: i32) -> String {
    let text = format!("{:.3}", f64::from(length) / 1000.0);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

impl Solid {
    fn corners(&self) -> impl Iterator<Item = [Point; 3]> + '_ {
        self.triangles
            .iter()
            .map(|triangle| triangle.map(|index| self.points[index as usize]))
    }

    /// As an STL file, in millimetres, written out as text: the same
    /// bytes every time.
    pub fn stl(&self, title: &str) -> String {
        let mut text = format!("solid {title}\n");
        for [a, b, c] in self.corners() {
            let (u, v) = (
                [0, 1, 2].map(|i| f64::from(b[i] - a[i])),
                [0, 1, 2].map(|i| f64::from(c[i] - a[i])),
            );
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
            let _ = writeln!(
                text,
                " facet normal {:.6} {:.6} {:.6}\n  outer loop",
                n[0] / long + 0.0,
                n[1] / long + 0.0,
                n[2] / long + 0.0
            );
            for [px, py, pz] in [a, b, c] {
                let _ = writeln!(text, "   vertex {} {} {}", mm(px), mm(py), mm(pz));
            }
            text.push_str("  endloop\n endfacet\n");
        }
        let _ = writeln!(text, "endsolid {title}");
        text
    }
}

/// Solids as one STEP file (ISO 10303-21, the AP214 schema), each a
/// faceted solid of flat faces: every program that reads STEP reads it,
/// and it says exactly the triangles the other files say. In
/// millimetres. No date, no path and no program's name is written, so
/// the same model is the same bytes.
pub fn step(title: &str, solids: &[&Solid]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut add = |line: String| -> usize {
        lines.push(line);
        lines.len()
    };
    let app =
        add("APPLICATION_CONTEXT('core data for automotive mechanical design processes')".into());
    add(format!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app})"
    ));
    let context = add(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let product = add(format!("PRODUCT('{title}','{title}','',(#{context}))"));
    let formation = add(format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
    let design = add(format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"
    ));
    let definition = add(format!(
        "PRODUCT_DEFINITION('design','',#{formation},#{design})"
    ));
    let shape = add(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
    let length = add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into());
    let angle = add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".into());
    let solid_angle = add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".into());
    let uncertainty = add(format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.001),#{length},'distance_accuracy_value','')"
    ));
    let geometric = add(format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{uncertainty}))\
         GLOBAL_UNIT_ASSIGNED_CONTEXT((#{length},#{angle},#{solid_angle}))REPRESENTATION_CONTEXT('',''))"
    ));
    let mut made = Vec::new();
    for solid in solids {
        let points: Vec<usize> = solid
            .points
            .iter()
            .map(|[x, y, z]| {
                add(format!(
                    "CARTESIAN_POINT('',({},{},{}))",
                    step_number(*x),
                    step_number(*y),
                    step_number(*z)
                ))
            })
            .collect();
        let mut faces = Vec::new();
        for [a, b, c] in &solid.triangles {
            let ring = add(format!(
                "POLY_LOOP('',(#{},#{},#{}))",
                points[*a as usize], points[*b as usize], points[*c as usize]
            ));
            let bound = add(format!("FACE_OUTER_BOUND('',#{ring},.T.)"));
            faces.push(format!("#{}", add(format!("FACE('',(#{bound}))"))));
        }
        let shell = add(format!("CLOSED_SHELL('',({}))", faces.join(",")));
        made.push(format!(
            "#{}",
            add(format!("FACETED_BREP('{}',#{shell})", solid.name))
        ));
    }
    let representation = add(format!(
        "FACETED_BREP_SHAPE_REPRESENTATION('{title}',({}),#{geometric})",
        made.join(",")
    ));
    add(format!(
        "SHAPE_DEFINITION_REPRESENTATION(#{shape},#{representation})"
    ));
    let mut text =
        String::from("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('faceted solids'),'2;1');\n");
    let _ = writeln!(
        text,
        "FILE_NAME('{title}.step','',(''),(''),'','','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;"
    );
    for (index, line) in lines.iter().enumerate() {
        let _ = writeln!(text, "#{}={line};", index + 1);
    }
    text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    text
}

/// A length as STEP writes a real number: always with its point.
fn step_number(length: i32) -> String {
    let text = mm(length);
    if text.contains('.') {
        text
    } else {
        format!("{text}.")
    }
}
