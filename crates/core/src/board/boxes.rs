//! The die-cast boxes as their maker draws them.
//!
//! Every figure here was read from the maker's own drawing of the box,
//! named in the record with the day it was read; none is written from
//! memory, and what a drawing does not state is in `not_known` and is
//! filled in nowhere. The drawings are Hammond Manufacturing's, one PDF
//! a box at `https://www.hammfg.com/files/parts/pdf/NAME.pdf`, read on
//! 2026-12-26. Lengths are in thousandths of a millimetre.
//!
//! How a drawing was read, where it leaves a choice:
//!
//! - It gives two sizes of the inside: one in the section (`INSIDE
//!   LENGTH`, `INSIDE WIDTH`) and a larger one in the view into the open
//!   box. The box is cast with draft, so the larger is taken as the
//!   opening at the rim and the smaller as the floor's. The angle itself
//!   is not printed.
//! - The view into the open box gives a second, smaller pair between
//!   the corner bosses the lid's screws go into. Half the difference is
//!   how far a boss stands in from each wall. How far down a boss
//!   reaches is not dimensioned; it is drawn to the floor, and is taken
//!   so.
//!
//! No maker's solid model is in this repository: the box is modelled
//! from these figures.

use serde::Serialize;

/// One box, as its drawing gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoxRecord {
    /// The maker's name for it: `1590B`.
    pub name: &'static str,
    /// What the size is commonly called besides, by other makers too.
    /// Another maker's casting of the name differs by fractions of a
    /// millimetre, and none of theirs was read.
    pub also: &'static [&'static str],
    pub maker: &'static str,
    /// The drawing the figures were read from, and the day.
    pub drawing: &'static str,
    pub read: &'static str,
    /// Outside, with the lid on: length, width, height.
    pub outside: [i32; 3],
    /// The opening at the rim, and the floor: length, width.
    pub inside_rim: [i32; 2],
    pub inside_floor: [i32; 2],
    /// From the floor to the rim.
    pub inside_height: i32,
    /// How thick the floor is: the face a pedal's controls come through.
    pub floor: i32,
    /// Between the corner bosses, along the length and across; none
    /// where the drawing gives no such pair.
    pub between_bosses: Option<[i32; 2]>,
    /// The lid's screws: how many, and their centres' spacing along the
    /// length and across the width. Six are the corners and the middle
    /// of each long side.
    pub screws: usize,
    pub screw_centres: [i32; 2],
    pub thread: &'static str,
    /// The screw the box comes with.
    pub screw: &'static str,
    /// The hole in the lid for one.
    pub lid_hole: i32,
    /// The lid: its thickness over all, with its rib.
    pub lid: i32,
    /// The maker's numbers for it, each with its finish.
    pub parts: &'static [(&'static str, &'static str)],
    /// What the drawing does not state.
    pub not_known: &'static [&'static str],
}

const MAKER: &str = "Hammond Manufacturing";
const SCREW: &str = "6-32 x 1/2 in cover screw";
const THREAD: &str = "6-32 UNC";
const COMMON: [&str; 4] = [
    "the draft angle of the walls (only the two inside sizes are given)",
    "the corner radii, inside and out",
    "any tolerance",
    "how far down a corner boss reaches (it is drawn to the floor)",
];

/// The boxes there are records of, smallest first.
pub const BOXES: [BoxRecord; 6] = [
    BoxRecord {
        name: "1590A",
        also: &[],
        maker: MAKER,
        drawing: "https://www.hammfg.com/files/parts/pdf/1590A.pdf",
        read: "2026-12-26",
        outside: [92_600, 38_500, 31_000],
        inside_rim: [89_100, 35_000],
        inside_floor: [87_800, 33_700],
        inside_height: 27_400,
        floor: 1_600,
        between_bosses: Some([76_650, 22_500]),
        screws: 4,
        screw_centres: [82_600, 28_500],
        thread: THREAD,
        screw: SCREW,
        lid_hole: 4_000,
        lid: 4_000,
        parts: &[
            ("1590A", "natural"),
            ("1590ABK", "black, textured"),
            ("1590WA", "natural, with a gasket"),
            ("1590WABK", "black, textured, with a gasket"),
        ],
        not_known: &COMMON,
    },
    BoxRecord {
        name: "1590B",
        also: &[],
        maker: MAKER,
        drawing: "https://www.hammfg.com/files/parts/pdf/1590B.pdf",
        read: "2026-12-26",
        outside: [112_400, 60_500, 31_000],
        inside_rim: [107_580, 56_500],
        inside_floor: [107_050, 55_450],
        inside_height: 27_000,
        floor: 2_000,
        between_bosses: Some([96_100, 44_500]),
        screws: 4,
        screw_centres: [102_100, 50_500],
        thread: THREAD,
        screw: SCREW,
        lid_hole: 4_000,
        lid: 4_000,
        parts: &[
            ("1590B", "natural"),
            ("1590BBK", "black, textured"),
            ("1590WB", "natural, with a gasket"),
            ("1590WBBK", "black, textured, with a gasket"),
        ],
        not_known: &COMMON,
    },
    BoxRecord {
        name: "1590N1",
        also: &["125B"],
        maker: MAKER,
        drawing: "https://www.hammfg.com/files/parts/pdf/1590N1.pdf",
        read: "2026-12-26",
        outside: [121_200, 65_500, 39_800],
        inside_rim: [117_700, 62_000],
        inside_floor: [115_910, 60_210],
        inside_height: 35_300,
        floor: 2_900,
        between_bosses: Some([104_100, 49_000]),
        screws: 4,
        screw_centres: [110_000, 55_500],
        thread: THREAD,
        screw: SCREW,
        lid_hole: 4_000,
        lid: 4_000,
        parts: &[
            ("1590N1", "natural"),
            ("1590N1BK", "black, textured"),
            ("1590WN1", "natural, with a gasket"),
            ("1590WN1BK", "black, textured, with a gasket"),
        ],
        not_known: &COMMON,
    },
    BoxRecord {
        name: "1590BB",
        also: &[],
        maker: MAKER,
        drawing: "https://www.hammfg.com/files/parts/pdf/1590BB.pdf",
        read: "2026-12-26",
        outside: [119_500, 94_000, 34_000],
        inside_rim: [113_830, 89_500],
        inside_floor: [112_660, 87_160],
        inside_height: 29_750,
        floor: 2_250,
        between_bosses: Some([103_500, 78_000]),
        screws: 4,
        screw_centres: [109_500, 84_000],
        thread: THREAD,
        screw: SCREW,
        lid_hole: 4_000,
        lid: 4_000,
        parts: &[
            ("1590BB", "natural"),
            ("1590BBBK", "black, textured"),
            ("1590WBB", "natural, with a gasket"),
            ("1590WBBBK", "black, textured, with a gasket"),
        ],
        not_known: &COMMON,
    },
    BoxRecord {
        name: "1590XX",
        also: &[],
        maker: MAKER,
        drawing: "https://www.hammfg.com/files/parts/pdf/1590XX.pdf",
        read: "2026-12-26",
        outside: [145_200, 121_200, 39_300],
        inside_rim: [140_700, 116_700],
        inside_floor: [139_000, 115_000],
        inside_height: 35_050,
        floor: 2_250,
        between_bosses: Some([126_000, 102_000]),
        screws: 4,
        screw_centres: [135_000, 111_000],
        thread: THREAD,
        screw: SCREW,
        lid_hole: 4_100,
        lid: 4_100,
        parts: &[
            ("1590XX", "natural"),
            ("1590XXBK", "black, textured"),
            ("1590WXX", "natural, with a gasket"),
            ("1590WXXBK", "black, textured, with a gasket"),
        ],
        not_known: &COMMON,
    },
    BoxRecord {
        name: "1590DD",
        also: &[],
        maker: MAKER,
        drawing: "https://www.hammfg.com/files/parts/pdf/1590DD.pdf",
        read: "2026-12-26",
        outside: [188_000, 120_000, 37_000],
        inside_rim: [182_990, 114_990],
        inside_floor: [179_260, 112_260],
        inside_height: 32_000,
        floor: 2_500,
        // The drawing gives the width between the two bosses in the
        // middle of the long sides (101.07), and none for the corners.
        between_bosses: None,
        screws: 6,
        screw_centres: [178_000, 110_000],
        thread: THREAD,
        screw: SCREW,
        lid_hole: 4_000,
        lid: 4_000,
        parts: &[
            ("1590DD", "natural"),
            ("1590DDBK", "black, textured"),
            ("1590WDD", "natural, with a gasket"),
            ("1590WDDBK", "black, textured, with a gasket"),
        ],
        not_known: &[
            "the draft angle of the walls (only the two inside sizes are given)",
            "the corner radii, inside and out",
            "any tolerance",
            "how far the corner bosses stand in from the walls",
            "how far down a boss reaches (it is drawn to the floor)",
        ],
    },
];

/// The record called `name`, by the maker's name or the size's common
/// one, whatever its case.
pub fn box_named(name: &str) -> Option<&'static BoxRecord> {
    BOXES.iter().find(|known| {
        known.name.eq_ignore_ascii_case(name)
            || known
                .also
                .iter()
                .any(|also| also.eq_ignore_ascii_case(name))
    })
}

impl BoxRecord {
    /// How thick a wall is at the rim, along the length's ends and
    /// along the sides: half of what the outside has over the opening.
    pub fn wall(&self) -> [i32; 2] {
        [
            (self.outside[0] - self.inside_rim[0]) / 2,
            (self.outside[1] - self.inside_rim[1]) / 2,
        ]
    }

    /// How far a corner boss stands in from the opening's edge, along
    /// the length and across; none where the drawing does not give it.
    pub fn boss(&self) -> Option<[i32; 2]> {
        let between = self.between_bosses?;
        Some([
            (self.inside_rim[0] - between[0]) / 2,
            (self.inside_rim[1] - between[1]) / 2,
        ])
    }

    /// The inside, `depth` under the floor's inner face: its length and
    /// width there, narrowest at the floor and widest at the rim.
    pub fn inside_at(&self, depth: i32) -> [i32; 2] {
        let depth = i64::from(depth.clamp(0, self.inside_height));
        let height = i64::from(self.inside_height.max(1));
        let at = |axis: usize| {
            let (floor, rim) = (
                i64::from(self.inside_floor[axis]),
                i64::from(self.inside_rim[axis]),
            );
            i32::try_from(floor + (rim - floor) * depth / height).unwrap_or(self.inside_rim[axis])
        };
        [at(0), at(1)]
    }

    /// Where the lid's screws are, from the lid's corner: along the
    /// width, then along the length, as a pedal's underside is seen.
    pub fn screw_places(&self) -> Vec<[i32; 2]> {
        let [length, width, _] = self.outside;
        let [along, across] = self.screw_centres;
        let (near, far) = ((width - across) / 2, (width + across) / 2);
        let (top, bottom) = ((length - along) / 2, (length + along) / 2);
        let mut places = vec![[near, top], [far, top], [near, bottom], [far, bottom]];
        if self.screws == 6 {
            places.extend([[near, length / 2], [far, length / 2]]);
        }
        places
    }

    /// What is known of it, and where from, a line each.
    pub fn text(&self) -> String {
        let mm = |length: i32| {
            let text = format!("{:.2}", f64::from(length) / 1000.0);
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        };
        let by = |sizes: &[i32]| {
            sizes
                .iter()
                .map(|size| mm(*size))
                .collect::<Vec<_>>()
                .join(" by ")
        };
        let mut text = format!("{}, {}", self.name, self.maker);
        if !self.also.is_empty() {
            text.push_str(&format!(
                " (the size called {}; another maker's casting of that name differs by fractions \
                 of a millimetre, and none was read)",
                self.also.join(", ")
            ));
        }
        text.push('\n');
        let mut line = |what: &str, said: String| text.push_str(&format!("  {what}: {said}\n"));
        line("outside, with its lid", format!("{} mm", by(&self.outside)));
        line("inside at the rim", format!("{} mm", by(&self.inside_rim)));
        line(
            "inside at the floor",
            format!("{} mm", by(&self.inside_floor)),
        );
        line("inside height", format!("{} mm", mm(self.inside_height)));
        line("floor", format!("{} mm thick", mm(self.floor)));
        let [ends, sides] = self.wall();
        line(
            "walls at the rim",
            format!("{} mm at the ends, {} mm at the sides", mm(ends), mm(sides)),
        );
        line(
            "corner bosses",
            match self.boss() {
                Some(boss) => format!("stand in {} mm from the opening's corners", by(&boss)),
                None => "not known".to_owned(),
            },
        );
        line(
            "lid",
            format!(
                "{} mm thick with its rib, held by {} screws ({}, thread {}) on centres of {} mm, \
                 through holes of {} mm",
                mm(self.lid),
                self.screws,
                self.screw,
                self.thread,
                by(&self.screw_centres),
                mm(self.lid_hole)
            ),
        );
        line(
            "maker's numbers",
            self.parts
                .iter()
                .map(|(number, finish)| format!("{number} ({finish})"))
                .collect::<Vec<_>>()
                .join(", "),
        );
        line("not known", self.not_known.join("; "));
        line("read from", format!("{} on {}", self.drawing, self.read));
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The figures of two boxes, typed here again from the maker's
    /// drawings (Hammond, 1590B.pdf and 1590N1.pdf, read 2026-12-26), in
    /// millimetres as they are printed.
    #[test]
    fn two_boxes_are_as_their_drawings_print_them() {
        let mm = |sizes: &[i32]| -> Vec<f64> {
            sizes.iter().map(|size| f64::from(*size) / 1000.0).collect()
        };
        let b = box_named("1590B").unwrap();
        assert_eq!(mm(&b.outside), [112.40, 60.50, 31.00]);
        assert_eq!(mm(&b.screw_centres), [102.10, 50.50]);
        assert_eq!(mm(&b.inside_rim), [107.58, 56.50]);
        assert_eq!(mm(&b.inside_floor), [107.05, 55.45]);
        assert_eq!(
            mm(&[b.inside_height, b.floor, b.lid, b.lid_hole]),
            [27.00, 2.00, 4.00, 4.00]
        );
        assert_eq!(mm(&b.between_bosses.unwrap()), [96.10, 44.50]);
        assert_eq!((b.screws, b.thread), (4, "6-32 UNC"));
        // The 125B size is Hammond's 1590N1.
        let n = box_named("125b").unwrap();
        assert_eq!(n.name, "1590N1");
        assert_eq!(mm(&n.outside), [121.20, 65.50, 39.80]);
        assert_eq!(mm(&n.screw_centres), [110.00, 55.50]);
        assert_eq!(mm(&n.inside_rim), [117.70, 62.00]);
        assert_eq!(mm(&n.inside_floor), [115.91, 60.21]);
        assert_eq!(
            mm(&[n.inside_height, n.floor, n.lid, n.lid_hole]),
            [35.30, 2.90, 4.00, 4.00]
        );
        assert_eq!(mm(&n.between_bosses.unwrap()), [104.10, 49.00]);
        // What follows from them: a boss of the 125B stands in 6.8 mm
        // along the length and 6.5 mm across, and its walls at the rim
        // are 1.75 mm.
        assert_eq!(mm(&n.boss().unwrap()), [6.80, 6.50]);
        assert_eq!(mm(&n.wall()), [1.75, 1.75]);
        // Half way down, the inside is half way between the two sizes.
        assert_eq!(n.inside_at(n.inside_height / 2), [116_805, 61_105]);
        assert_eq!(n.inside_at(0), n.inside_floor);
        assert_eq!(n.inside_at(1_000_000), n.inside_rim);
    }

    #[test]
    fn every_box_names_its_drawing_and_is_whole() {
        for known in &BOXES {
            assert!(
                known.drawing.starts_with("https://www.hammfg.com/")
                    && known.drawing.ends_with(".pdf")
            );
            assert_eq!(known.read, "2026-12-26");
            assert!(known.text().contains(known.drawing), "{}", known.text());
            assert!(!known.not_known.is_empty());
            for axis in 0..2 {
                // The floor is inside the rim, the rim inside the box,
                // and the screws between the bosses' walls and the edge.
                assert!(
                    known.inside_floor[axis] < known.inside_rim[axis],
                    "{}",
                    known.name
                );
                assert!(
                    known.inside_rim[axis] < known.outside[axis],
                    "{}",
                    known.name
                );
                assert!(
                    known.screw_centres[axis] < known.outside[axis],
                    "{}",
                    known.name
                );
            }
            assert_eq!(known.screw_places().len(), known.screws);
            assert!(
                known.inside_height + known.floor < known.outside[2],
                "{}",
                known.name
            );
        }
        assert!(box_named("1590DD").unwrap().boss().is_none());
        assert!(box_named("1590Z").is_none());
    }
}
