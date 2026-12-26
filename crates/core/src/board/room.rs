//! The room things take on a board, and whether two of them are in each
//! other's way.
//!
//! A thing's room is its footprint's courtyard where it is placed. Two
//! things on one side may not share room. Two on opposite sides may lie
//! over each other, as a potentiometer on the back lies over resistors on
//! the front, except where one's pads go through the board into the
//! other's room.

use super::{Board, Footprint, Key, Placed, Point};

/// How much nearer than its courtyard a part may stand on a stripboard,
/// on each side.
const CLOSER: i32 = 400;

/// A thing with a place, as the room it takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Room {
    /// `R1`, `port in`, `pad gnd`.
    pub name: String,
    pub side: String,
    /// The box its courtyard fits in: left, top, right, bottom.
    pub yard: [i32; 4],
    /// The boxes of its pads that have a hole, which are on both sides.
    pub through: Vec<[i32; 4]>,
}

/// Whether two boxes share more than an edge.
pub(crate) fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// The box a set of points fits in.
fn around(points: impl Iterator<Item = Point>) -> Option<[i32; 4]> {
    points.fold(None, |all, [x, y]| {
        Some(all.map_or([x, y, x, y], |all: [i32; 4]| {
            [all[0].min(x), all[1].min(y), all[2].max(x), all[3].max(y)]
        }))
    })
}

impl Room {
    /// The room a thing takes with this footprint, where it is placed.
    pub fn of(placed: &Placed, footprint: &Footprint) -> Option<Self> {
        let key = placed.key()?;
        let [l, t, r, b] = footprint.courtyard;
        let yard = around(
            [[l, t], [r, t], [r, b], [l, b]]
                .into_iter()
                .filter_map(|corner| placed.point(corner)),
        )?;
        let through = footprint
            .pads
            .iter()
            .filter(|pad| pad.drill > 0)
            .filter_map(|pad| {
                let [w, h] = [pad.size[0] / 2, pad.size[1] / 2];
                around(
                    [[-w, -h], [w, -h], [w, h], [-w, h]]
                        .into_iter()
                        .filter_map(|[dx, dy]| placed.point([pad.at[0] + dx, pad.at[1] + dy])),
                )
            })
            .collect();
        Some(Self {
            name: key.to_string(),
            side: placed.side.clone(),
            yard,
            through,
        })
    }

    /// Whether this and another are in each other's way, with `gap`
    /// between what is on one side.
    pub fn clashes(&self, other: &Self, gap: i32) -> bool {
        if self.side == other.side {
            let [l, t, r, b] = self.yard;
            return overlap([l - gap, t - gap, r + gap, b + gap], other.yard);
        }
        self.through.iter().any(|pad| overlap(*pad, other.yard))
            || other.through.iter().any(|pad| overlap(*pad, self.yard))
    }
}

/// Whether a point is inside a closed shape, its edge counted as inside.
fn inside(shape: &[Point], point: Point) -> bool {
    let (px, py) = (i64::from(point[0]), i64::from(point[1]));
    let mut within = false;
    for index in 0..shape.len() {
        let a = shape[index];
        let b = shape[(index + 1) % shape.len()];
        let (ax, ay, bx, by) = (
            i64::from(a[0]),
            i64::from(a[1]),
            i64::from(b[0]),
            i64::from(b[1]),
        );
        // On this edge.
        let cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
        if cross == 0
            && px >= ax.min(bx)
            && px <= ax.max(bx)
            && py >= ay.min(by)
            && py <= ay.max(by)
        {
            return true;
        }
        if (ay > py) != (by > py) {
            // Where the edge crosses the point's height, against the point.
            let side = cross * if by > ay { 1 } else { -1 };
            if side > 0 {
                within = !within;
            }
        }
    }
    within
}

impl Board {
    /// The room of everything that has a place and a footprint, in the
    /// board's order.
    pub fn rooms(&self) -> Vec<Room> {
        self.parts
            .iter()
            .filter_map(|placed| self.room_in(placed))
            .collect()
    }

    /// The room a thing takes on this board. On a stripboard parts stand
    /// shoulder to shoulder, a hole apart, so each is given a little
    /// less than its courtyard.
    pub(crate) fn room_in(&self, placed: &Placed) -> Option<Room> {
        let mut room = Room::of(placed, self.footprint(&placed.footprint)?)?;
        if self.strips.is_some() {
            let [l, t, r, b] = room.yard;
            let by = |low: i32, high: i32| ((high - low) / 2 - 100).clamp(0, CLOSER);
            let (dx, dy) = (by(l, r), by(t, b));
            room.yard = [l + dx, t + dy, r - dx, b - dy];
        }
        Some(room)
    }

    /// Whether a box is on the board: all four corners inside its
    /// outline. A board with no outline holds anything.
    pub fn holds(&self, yard: [i32; 4]) -> bool {
        if self.outline.len() < 3 {
            return true;
        }
        let [l, t, r, b] = yard;
        [[l, t], [r, t], [r, b], [l, b]]
            .into_iter()
            .all(|corner| inside(&self.outline, corner))
    }

    /// The room `key` would take.
    pub fn room_of(&self, key: Key<'_>) -> Option<Room> {
        self.room_in(self.placed(key)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(side: &str, yard: [i32; 4], through: &[[i32; 4]]) -> Room {
        Room {
            name: "X1".to_owned(),
            side: side.to_owned(),
            yard,
            through: through.to_vec(),
        }
    }

    #[test]
    fn things_on_one_side_share_no_room_and_pads_go_through() {
        let a = room("front", [0, 0, 10, 10], &[]);
        // Edge to edge is not sharing; with a gap asked for, it is too near.
        assert!(!a.clashes(&room("front", [10, 0, 20, 10], &[]), 0));
        assert!(a.clashes(&room("front", [10, 0, 20, 10], &[]), 1));
        assert!(a.clashes(&room("front", [9, 9, 20, 20], &[]), 0));
        // On the other side it may lie right over it,
        assert!(!a.clashes(&room("back", [0, 0, 10, 10], &[]), 5));
        // unless a pad of either comes through into the other's room.
        let pot = room("back", [0, 0, 10, 10], &[[4, 4, 6, 6]]);
        assert!(a.clashes(&pot, 0) && pot.clashes(&a, 0));
        let aside = room("back", [0, 0, 30, 10], &[[24, 4, 26, 6]]);
        assert!(!a.clashes(&aside, 0));
    }

    #[test]
    fn a_shape_holds_what_is_inside_it() {
        // An L: a square with its top right quarter cut away.
        let shape = [[0, 0], [10, 0], [10, 10], [20, 10], [20, 20], [0, 20]];
        for (point, wanted) in [
            ([5, 5], true),
            ([15, 15], true),
            ([15, 5], false),
            ([0, 0], true),
            ([10, 5], true),
            ([20, 20], true),
            ([21, 15], false),
            ([5, 21], false),
            ([-1, 10], false),
        ] {
            assert_eq!(inside(&shape, point), wanted, "{point:?}");
        }
        let mut board = Board::empty();
        assert!(board.holds([0, 0, 100, 100]));
        board.outline = shape.to_vec();
        assert!(board.holds([1, 1, 9, 19]));
        assert!(board.holds([0, 10, 20, 20]));
        assert!(!board.holds([5, 5, 15, 15]));
    }
}
