//! Enclosures a board is made for: the die-cast boxes pedals are built
//! in. A template says how large the box is, the board that fits it with
//! its controls mounted on it, and where on that board the controls come
//! through the box's face.
//!
//! A box's size is its maker's, read from the maker's drawing
//! (`boxes.rs`, which names each drawing). The board that goes in it,
//! and where the controls come through, are ours: a way to lay a pedal
//! out, not anything a maker says.

use serde::Serialize;

use super::{Point, mm};

/// One box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Enclosure {
    pub name: &'static str,
    pub about: &'static str,
    /// Outside, with its face towards you and its jacks' end up: across,
    /// down and deep.
    pub outer: [i32; 3],
    /// The board that fits it, across and down.
    pub board: [i32; 2],
    /// Where the board's corner is on the face, from the face's own.
    pub board_at: Point,
}

/// How far apart two controls' shafts are at the least: a 16 mm
/// potentiometer and room for a knob's skirt.
const CONTROL_PITCH: i32 = 19_000;
/// How far the first row of shafts is from the board's top, and a row
/// from the next: a 16 mm potentiometer's pins are 16 mm under its
/// shaft and the next one's body 8.5 mm over its own, as their sheet
/// has them, and what is left is room between the two.
const FIRST_ROW: i32 = 11_000;
const ROW_PITCH: i32 = 27_000;
/// What a row was from the next while `POT-16` had its shaft 7.5 mm from
/// its pins, which no terminal of the part has.
const ROW_PITCH_BEFORE: i32 = 21_000;
/// How far under a row of controls a lamp is: clear of a control's
/// pins, which are 16 mm under its shaft, and of the name under it.
const LAMP_UNDER: i32 = 21_000;
/// How near the board's lower edge a lamp may be.
const LAMP_EDGE: i32 = 4_000;

/// Where `count` controls come through, on a board `width` across: in
/// rows from the top, as many across as there is room for, each row
/// spread evenly. In board coordinates, seen from the front.
pub fn controls_across(width: i32, count: usize) -> Vec<Point> {
    rows_across(width, count, ROW_PITCH)
}

/// Where they came through while a row was 21 mm from the next: where a
/// board laid out then has them.
pub(crate) fn controls_across_before(width: i32, count: usize) -> Vec<Point> {
    rows_across(width, count, ROW_PITCH_BEFORE)
}

fn rows_across(width: i32, count: usize, pitch: i32) -> Vec<Point> {
    // Half a millimetre of board outside the outermost bodies.
    let across = usize::try_from((width - 1_000) / CONTROL_PITCH)
        .unwrap_or(0)
        .max(1);
    let mut places = Vec::new();
    let mut left = count;
    let mut row = 0;
    while left > 0 {
        let here = left.min(across);
        for index in 0..here {
            // Whole tenths of a millimetre, so a drill can be set to it.
            let x = (2 * index as i32 + 1) * width / (2 * here as i32);
            places.push([x / 100 * 100, FIRST_ROW + row * pitch]);
        }
        left -= here;
        row += 1;
    }
    places
}

/// Where a lamp comes through under `controls` controls on a board
/// `width` across and `height` down, and the next beside it. On a board
/// too short for a row's pitch under its controls the lamp is as low as
/// the board lets it be, and the check says if that is in a control's
/// way.
pub fn lamps_across(width: i32, height: i32, controls: usize, count: usize) -> Vec<Point> {
    let rows = controls_across(width, controls)
        .last()
        .map_or(0, |last| (last[1] - FIRST_ROW) / ROW_PITCH + 1);
    let y = if rows == 0 {
        FIRST_ROW
    } else {
        (FIRST_ROW + (rows - 1) * ROW_PITCH + LAMP_UNDER).min((height - LAMP_EDGE) / 100 * 100)
    };
    (0..count)
        .map(|index| {
            let x = (2 * index as i32 + 1) * width / (2 * count as i32);
            [x / 100 * 100, y]
        })
        .collect()
}

/// How wide a jack and a supply socket are behind a panel, as the
/// enclosure's kinds have them, and what is left between two.
const JACK_BODY: i32 = 14_750;
const SOCKET_BODY: i32 = 16_170;
const BESIDE: i32 = 1_000;

impl Enclosure {
    /// How far from a side a jack is on the jacks' end, where the end
    /// holds two jacks with the supply socket between them; none where
    /// it is too narrow, and the jacks go through the sides. A jack's
    /// body has to clear the boss in the corner that the lid's screw
    /// goes into, as the maker's drawing has it.
    pub fn end_jacks(&self) -> Option<i32> {
        let record = super::boxes::box_named(self.name)?;
        let boss = record.boss()?;
        let clear = record.wall()[1] + boss[1] + JACK_BODY / 2;
        // On a half millimetre, at least a quarter clear of the boss.
        let from_side = (clear + 250 + 499) / 500 * 500;
        let between = self.outer[0] - 2 * from_side - JACK_BODY;
        (between >= SOCKET_BODY + 2 * BESIDE).then_some(from_side)
    }

    /// Where `count` controls come through, in the board's coordinates.
    pub fn controls(&self, count: usize) -> Vec<Point> {
        controls_across(self.board[0], count)
    }

    /// In one line, for a list.
    pub fn line(&self) -> String {
        let said = |length: i32| super::said(length).trim_end_matches(" mm").to_owned();
        format!(
            "{}: {} by {} by {} mm, a board of {} by {} mm; {}",
            self.name,
            said(self.outer[0]),
            said(self.outer[1]),
            said(self.outer[2]),
            said(self.board[0]),
            said(self.board[1]),
            self.about
        )
    }
}

/// How far under the jacks' end the board is where the jacks come
/// through that end, in millimetres: a jack put in from behind reaches
/// 22 mm in from the wall's inside, as its sheet has it, the wall is 2 to
/// 3 mm, and a millimetre is left.
const JACKS_END: f64 = 26.0;

fn made(name: &'static str, about: &'static str, board: [f64; 2], from_top: f64) -> Enclosure {
    // As a pedal is held: its width across, its length down.
    let [length, width, height] = super::boxes::box_named(name)
        .expect("a template is of a box there is a record of")
        .outside;
    let outer = [width, length, height];
    let board = board.map(mm);
    Enclosure {
        name,
        about,
        outer,
        board,
        // In the middle across, to a tenth of a millimetre, and so far
        // under the jacks' end.
        board_at: [(outer[0] - board[0]) / 2 / 100 * 100, mm(from_top)],
    }
}

/// The boxes there are templates for, smallest first.
pub fn enclosures() -> &'static [Enclosure] {
    static ALL: std::sync::OnceLock<Vec<Enclosure>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        vec![
            made(
                "1590A",
                "the narrow one: one control across, for a booster or a buffer",
                [32.0, 46.0],
                18.0,
            ),
            made(
                "1590B",
                "the small standard box: two controls across",
                [53.0, 50.0],
                JACKS_END,
            ),
            made(
                "125B",
                "the tall standard box, with room for jacks at the top: three controls across \
                 (the size Hammond makes as the 1590N1, whose figures these are)",
                [58.0, 62.0],
                JACKS_END,
            ),
            made(
                "1590BB",
                "the wide box, for many controls or two footswitches: four controls across",
                [86.0, 62.0],
                JACKS_END,
            ),
            made(
                "1590XX",
                "the large box, for a big circuit or several in one: five controls across",
                [112.0, 80.0],
                JACKS_END,
            ),
            made(
                "1590DD",
                "the largest, held upright here: five controls across and a long board",
                [110.0, 110.0],
                JACKS_END,
            ),
        ]
    })
}

/// The template called `name`, whatever its case.
pub fn enclosure_named(name: &str) -> Option<&'static Enclosure> {
    enclosures()
        .iter()
        .find(|known| known.name.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_are_in_rows_that_fit_the_board() {
        let box_125b = enclosure_named("125b").unwrap();
        assert_eq!(box_125b.name, "125B");
        // Three across in a 125B, spread evenly over its board's 58 mm,
        // each on a tenth of a millimetre.
        assert_eq!(
            box_125b.controls(3),
            [[9_600, 11_000], [29_000, 11_000], [48_300, 11_000]]
        );
        // A fourth and a fifth start a second row, spread over the same
        // width.
        assert_eq!(
            box_125b.controls(5)[3..],
            [[14_500, 38_000], [43_500, 38_000]]
        );
        assert_eq!(box_125b.controls(1), [[29_000, 11_000]]);
        assert!(box_125b.controls(0).is_empty());
        // One across in the narrow box, whatever number there is.
        let narrow = enclosure_named("1590A").unwrap();
        assert_eq!(narrow.controls(2), [[16_000, 11_000], [16_000, 38_000]]);
        // Two shafts in a row are never nearer than a knob allows.
        for known in enclosures() {
            for count in 1..=8 {
                let places = known.controls(count);
                assert_eq!(places.len(), count);
                for pair in places.windows(2) {
                    if pair[0][1] == pair[1][1] {
                        assert!(pair[1][0] - pair[0][0] >= CONTROL_PITCH, "{}", known.name);
                    }
                }
                for place in places {
                    assert!(place[0] > 8_000 && place[0] < known.board[0] - 8_000);
                }
            }
            // The board is inside the box, with its walls to spare.
            assert!(known.board[0] + 4_000 <= known.outer[0], "{}", known.name);
            assert!(known.board_at[1] + known.board[1] < known.outer[1]);
            assert!(known.line().starts_with(known.name));
        }
        // A lamp is under the last row, in the middle.
        assert_eq!(lamps_across(60_000, 62_000, 3, 1), [[30_000, 32_000]]);
        assert_eq!(lamps_across(60_000, 66_000, 5, 1), [[30_000, 59_000]]);
        // On a board too short for that, as low as the board lets it be.
        assert_eq!(lamps_across(54_000, 50_000, 3, 1), [[27_000, 46_000]]);
        assert_eq!(
            lamps_across(60_000, 62_000, 0, 2),
            [[15_000, 11_000], [45_000, 11_000]]
        );
    }
}
