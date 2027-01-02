//! Where the names of the things on a board are printed.
//!
//! A name is printed on each side its thing has pads on: the side it
//! stands on, and for a part with leads through the board the other
//! side too, where it is soldered. A name is put where it is clear of
//! every pad and hole, of every outline printed on that side, of the
//! board's own words, of every other name and of the edge: in the
//! middle of the room its thing takes where that is clear, or beside
//! it. A name with no clear room is not printed over something else:
//! it is left out and said ([`Print::unplaced`]).
//!
//! This is the one place that is worked out: the Gerber print and the
//! KiCad board both ask here.

use super::fab::{PRINT_LINE, PRINT_TALL};
use super::rules::inside_by;
use super::{Board, Key, Point};

/// How far a name keeps from a pad, a hole, an outline and another
/// name: ours, a line's width.
pub const PRINT_CLEAR: i32 = 150;
/// How far from the room a thing takes a name beside it is set.
const BESIDE: i32 = 300;
/// How many strokes a printed circle is drawn in.
const AROUND: i32 = 32;

/// A name printed on a side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printed {
    /// Which of the board's things it names, as a place in its `parts`.
    pub of: usize,
    pub name: String,
    /// The middle of the name.
    pub at: Point,
}

/// The names printed on one side.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Print {
    pub names: Vec<Printed>,
    /// The things with pads on the side whose names found no clear room.
    pub unplaced: Vec<String>,
}

/// Left, top, right, bottom.
type Area = [i32; 4];

fn meet(a: Area, b: Area) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

fn grown(area: Area, by: i32) -> Area {
    [area[0] - by, area[1] - by, area[2] + by, area[3] + by]
}

/// Which side of the line from `a` to `b` a point is on.
fn side(a: Point, b: Point, p: Point) -> i64 {
    let cross = i64::from(b[0] - a[0]) * i64::from(p[1] - a[1])
        - i64::from(b[1] - a[1]) * i64::from(p[0] - a[0]);
    cross.signum()
}

fn cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    side(a, b, c) * side(a, b, d) < 0 && side(c, d, a) * side(c, d, b) < 0
}

/// Whether a stroke from `a` to `b` comes into an area.
fn stroke_meets(a: Point, b: Point, area: Area) -> bool {
    let [l, t, r, bottom] = area;
    let within = |p: Point| p[0] > l && p[0] < r && p[1] > t && p[1] < bottom;
    if within(a) || within(b) {
        return true;
    }
    let corners = [[l, t], [r, t], [r, bottom], [l, bottom]];
    (0..4).any(|at| cross(a, b, corners[at], corners[(at + 1) % 4]))
        // Along a diagonal, through two corners.
        || (cross(a, b, corners[0], corners[2]) || cross(a, b, corners[1], corners[3]))
}

/// The room a name of so many letters takes about its middle.
fn room(letters: usize, tall: i32, turned: u16, middle: Point) -> Area {
    let (half_wide, half_tall) = (letters as i32 * tall / 2, tall / 2);
    let (x, y) = match turned % 180 {
        0 => (half_wide, half_tall),
        90 => (half_tall, half_wide),
        _ => (half_wide.max(half_tall), half_wide.max(half_tall)),
    };
    [middle[0] - x, middle[1] - y, middle[0] + x, middle[1] + y]
}

/// What is in a name's way on a side.
struct Taken {
    areas: Vec<Area>,
    strokes: Vec<[Point; 2]>,
    edge: Vec<[f64; 2]>,
}

impl Taken {
    fn clear(&self, name: Area) -> bool {
        let kept = grown(name, PRINT_LINE / 2 + PRINT_CLEAR);
        let corners = [
            [kept[0], kept[1]],
            [kept[2], kept[1]],
            [kept[2], kept[3]],
            [kept[0], kept[3]],
        ];
        corners
            .iter()
            .all(|p| inside_by([f64::from(p[0]), f64::from(p[1])], &self.edge) >= 0.0)
            && !self.areas.iter().any(|area| meet(*area, kept))
            && !self
                .strokes
                .iter()
                .any(|stroke| stroke_meets(stroke[0], stroke[1], kept))
    }
}

impl Board {
    /// The strokes of a thing's printed outline, where it lies.
    pub(super) fn outline_strokes(&self, of: usize) -> Vec<[[f64; 2]; 2]> {
        let placed = &self.parts[of];
        let Some(footprint) = self.footprint(&placed.footprint) else {
            return Vec::new();
        };
        let on = |local: Point| {
            placed
                .point(local)
                .map(|at| [f64::from(at[0]), f64::from(at[1])])
        };
        let mut strokes = Vec::new();
        for line in &footprint.lines {
            if let (Some(a), Some(b)) = (on([line[0], line[1]]), on([line[2], line[3]])) {
                strokes.push([a, b]);
            }
        }
        for circle in &footprint.circles {
            let Some(middle) = on([circle[0], circle[1]]) else {
                continue;
            };
            // A circle as a run of short strokes.
            let around: Vec<[f64; 2]> = (0..=AROUND)
                .map(|step| {
                    let turn = f64::from(step) * std::f64::consts::TAU / f64::from(AROUND);
                    [
                        middle[0] + f64::from(circle[2]) * turn.cos(),
                        middle[1] + f64::from(circle[2]) * turn.sin(),
                    ]
                })
                .collect();
            for pair in around.windows(2) {
                strokes.push([pair[0], pair[1]]);
            }
        }
        strokes
    }

    /// The names printed on a side, `front` or `back`, each where it is
    /// clear of everything else there, and the ones that found no room.
    pub fn print(&self, side: &str) -> Print {
        let mut taken = Taken {
            areas: Vec::new(),
            strokes: Vec::new(),
            edge: self
                .outline
                .iter()
                .map(|p| [f64::from(p[0]), f64::from(p[1])])
                .collect(),
        };
        for hole in &self.holes {
            // With what is kept clear about it: a washer covers a name.
            let half = hole.drill / 2 + hole.clear;
            taken.areas.push([
                hole.at[0] - half,
                hole.at[1] - half,
                hole.at[0] + half,
                hole.at[1] + half,
            ]);
        }
        // A via is a hole too, whatever covers its copper.
        for via in &self.vias {
            let half = via.size.max(via.drill) / 2;
            taken.areas.push([
                via.at[0] - half,
                via.at[1] - half,
                via.at[0] + half,
                via.at[1] + half,
            ]);
        }
        // What is to be named here: the thing, the room it takes on
        // this side, and whether it stands on it.
        let mut wanted: Vec<(usize, &str, Area, bool)> = Vec::new();
        for (of, placed) in self.parts.iter().enumerate() {
            let (Some(key), Some(footprint)) = (placed.key(), self.footprint(&placed.footprint))
            else {
                continue;
            };
            if placed.at.is_none() {
                continue;
            }
            let here = placed.side == side;
            let mut through: Option<Area> = None;
            for pad in &footprint.pads {
                if !here && pad.drill == 0 {
                    continue;
                }
                let Some(at) = placed.point(pad.at) else {
                    continue;
                };
                let (x, y) = match placed.rot % 180 {
                    0 => (pad.size[0] / 2, pad.size[1] / 2),
                    90 => (pad.size[1] / 2, pad.size[0] / 2),
                    _ => {
                        let far = pad.size[0].max(pad.size[1]);
                        (far / 2, far / 2)
                    }
                };
                let area = [at[0] - x, at[1] - y, at[0] + x, at[1] + y];
                taken.areas.push(area);
                through = Some(through.map_or(area, |known| {
                    [
                        known[0].min(area[0]),
                        known[1].min(area[1]),
                        known[2].max(area[2]),
                        known[3].max(area[3]),
                    ]
                }));
            }
            for hole in &footprint.holes {
                if let Some(at) = placed.point([hole[0], hole[1]]) {
                    let half = hole[2] / 2;
                    taken
                        .areas
                        .push([at[0] - half, at[1] - half, at[0] + half, at[1] + half]);
                }
            }
            let about = if here {
                taken
                    .strokes
                    .extend(self.outline_strokes(of).into_iter().map(|[a, b]| {
                        [
                            [a[0].round() as i32, a[1].round() as i32],
                            [b[0].round() as i32, b[1].round() as i32],
                        ]
                    }));
                let [l, t, r, b] = footprint.courtyard;
                let corners: Vec<Point> = [[l, t], [r, t], [r, b], [l, b]]
                    .into_iter()
                    .filter_map(|corner| placed.point(corner))
                    .collect();
                let xs = || corners.iter().map(|p| p[0]);
                let ys = || corners.iter().map(|p| p[1]);
                match (xs().min(), ys().min(), xs().max(), ys().max()) {
                    (Some(l), Some(t), Some(r), Some(b)) => Some([l, t, r, b]),
                    _ => None,
                }
            } else {
                through
            };
            let name = match key {
                Key::Part(name) | Key::Port(name) | Key::Pad(name) => name,
            };
            if let Some(about) = about {
                wanted.push((of, name, about, here));
            }
        }
        for text in self.texts.iter().filter(|text| text.side == side) {
            taken.areas.push(room(
                text.text.chars().count(),
                text.size,
                text.rot,
                text.at,
            ));
        }
        let mut print = Print::default();
        let mut waiting = Vec::new();
        // First the names that are clear in the middle of their own
        // things, where one looks for them.
        for (of, name, about, here) in wanted {
            let middle = [(about[0] + about[2]) / 2, (about[1] + about[3]) / 2];
            let area = room(name.chars().count(), PRINT_TALL, 0, middle);
            if here && taken.clear(area) {
                taken.areas.push(area);
                print.names.push(Printed {
                    of,
                    name: name.to_owned(),
                    at: middle,
                });
            } else {
                waiting.push((of, name, about));
            }
        }
        // Then the rest, beside theirs: above, below, to the right, to
        // the left, each of those towards either end, and last among
        // its own pads.
        for (of, name, about) in waiting {
            let [l, t, r, b] = about;
            let (cx, cy) = ((l + r) / 2, (t + b) / 2);
            let wide = name.chars().count() as i32 * PRINT_TALL / 2;
            let tall = PRINT_TALL / 2;
            let out = BESIDE + PRINT_LINE / 2;
            let (above, below) = (t - tall - out, b + tall + out);
            let (right, left) = (r + wide + out, l - wide - out);
            let tries = [
                [cx, above],
                [cx, below],
                [right, cy],
                [left, cy],
                [l + wide, above],
                [r - wide, above],
                [l + wide, below],
                [r - wide, below],
                [right, t + tall],
                [right, b - tall],
                [left, t + tall],
                [left, b - tall],
                // Between its own pads, for one that does not stand here.
                [cx, cy],
            ];
            let found = tries
                .into_iter()
                .find(|middle| taken.clear(room(name.chars().count(), PRINT_TALL, 0, *middle)));
            match found {
                Some(middle) => {
                    taken
                        .areas
                        .push(room(name.chars().count(), PRINT_TALL, 0, middle));
                    print.names.push(Printed {
                        of,
                        name: name.to_owned(),
                        at: middle,
                    });
                }
                None => print.unplaced.push(name.to_owned()),
            }
        }
        print.names.sort_by_key(|printed| printed.of);
        print
    }
}
