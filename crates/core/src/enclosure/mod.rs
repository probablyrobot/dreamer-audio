//! The box a circuit lives in: what `enclosure.json` holds, the one way
//! it is written, what is changed by an operation, and what is left to
//! do or wrong with it. No I/O.
//!
//! A box is a standard die-cast one (the sizes boards have templates
//! for) or a parametric one: a tray folded from sheet, an extrusion with
//! end panels, a cabinet of boards. It has a material, which is a record
//! of the catalogue, and things that come through its panels: the
//! circuit's controls, its ports as jacks and sockets, its tubes, and
//! whatever else is drilled or cut. Which controls and ports there are
//! is read from the circuit each time and never copied here.
//!
//! Lengths are whole micrometres. The box is `size` across, from back to
//! front, and high. Its panels are `top`, `bottom`, `front`, `back`,
//! `left` and `right`, each seen from outside: the top with its back
//! edge up, the sides with the top's edge up. A place on a panel is from
//! its top left corner as it is seen. A pedal's face is its top, and its
//! jacks' end its back.

pub mod art;
pub mod ask;
pub mod candidate;
pub mod chassis;
mod draw;
pub mod hardware;
pub mod letters;
pub mod paint;
pub mod scene;
pub mod shade;
pub mod solid;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::board::boxes::{BoxRecord, box_named};
use crate::board::{Board, Key, enclosure_named, said};
use crate::bom::{Extra, money, money_text};
use crate::circuit::{Circuit, Unit, natural_order, parse_quantity, split_reference};
use crate::parts::Part;

pub use draw::{BEND_RADIUS, Flat, K_FACTOR, Sheet, bend_deduction};

/// The name of a project's enclosure file.
pub const FILE: &str = "enclosure.json";
pub const FORMAT: u32 = 1;
/// The kind of a catalogue part that is a material.
pub const MATERIAL: &str = crate::parts::CATALOGUE_ONLY[1];
/// The names of a box's panels.
pub const PANELS: [&str; 6] = ["top", "bottom", "front", "back", "left", "right"];
/// How thick the wall of a die-cast box is taken to be where no
/// drawing of it was read.
pub const CAST_WALL: i32 = 2_000;
/// The voltage above which a supply is taken to mean equipment fed from
/// the mains, unless the enclosure says.
pub const HAZARDOUS: f64 = 60.0;
/// A 16 mm potentiometer's tab against turning: how far its hole is
/// from the shaft's, and how wide, as the maker's sheet has them for
/// the panel (Taiwan Alpha, RV16AF: 7.8 mm and 3.0 mm). It is to the
/// left of the shaft as the panel is seen, which is where it is with
/// the terminals towards the panel's lower edge.
pub const TAB_AWAY: i32 = 7_800;
pub const TAB_HOLE: i32 = 3_000;
/// How far a hole may be from where the part on the board comes through
/// it: a tenth of a millimetre, which is what a place is rounded to.
pub const OVER_ITS_PART: i32 = 100;
/// How near a wall or another thing the board may come.
pub const CLEARANCE: i32 = 1_000;
/// What a finish is called. All but `bare` cover the surface with
/// something that does not conduct.
pub const FINISHES: [&str; 5] = ["bare", "painted", "powder", "anodised", "varnished"];

/// How much a surface shines, for the look of it: none, some, much.
pub const GLOSSES: [&str; 3] = ["matte", "satin", "gloss"];

/// What the part of a thing that stands out of its panel is made of,
/// for the look of it only: nothing is weighed or priced by it.
pub const MADE_OF: [&str; 2] = ["plastic", "metal"];

/// How a thing looks where it stands out of its panel: the knob of a
/// control, the lever of a switch, the lens of a lamp. What is not said
/// is its kind's usual.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finish {
    /// As `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// One of [`MADE_OF`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_of: Option<String>,
    /// One of [`GLOSSES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gloss: Option<String>,
}

impl Finish {
    pub fn is_empty(&self) -> bool {
        self.colour.is_none() && self.made_of.is_none() && self.gloss.is_none()
    }

    /// In words: `#aa0000, metal, gloss`.
    pub fn said(&self) -> String {
        [&self.colour, &self.made_of, &self.gloss]
            .into_iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn problems(&self, whose: &str) -> Vec<String> {
        let mut found = Vec::new();
        if self
            .colour
            .as_deref()
            .is_some_and(|colour| !art::is_colour(colour))
        {
            found.push(format!("the colour of {whose} is written as `#rrggbb`"));
        }
        if let Some(made_of) = &self.made_of
            && !MADE_OF.contains(&made_of.as_str())
        {
            found.push(format!(
                "`{made_of}` is not what {whose} can be made of here; there are: {}",
                MADE_OF.join(", ")
            ));
        }
        if let Some(gloss) = &self.gloss
            && !GLOSSES.contains(&gloss.as_str())
        {
            found.push(format!(
                "`{gloss}` is not a gloss; there are: {}",
                GLOSSES.join(", ")
            ));
        }
        found
    }
}

/// Where a kind's figures were read: whose sheet, of which part, at
/// which address, on which day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    pub whose: &'static str,
    pub part: &'static str,
    pub page: &'static str,
    pub day: &'static str,
}

/// What lies on the outside of a panel round a thing's hole: a knob, a
/// washer, a collar, a flange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outside {
    /// Across and down; a round one's diameter twice.
    pub size: [i32; 2],
    pub round: bool,
    pub what: &'static str,
}

const fn round_outside(across: i32, what: &'static str) -> Option<Outside> {
    Some(Outside {
        size: [across, across],
        round: true,
        what,
    })
}

/// What comes through a panel: the hole it takes, how wide it is behind
/// the panel and how far it reaches in, what lies round its hole
/// outside, and the screws beside it. A kind that names a sheet is that
/// maker's part as the sheet has it; `said` tells which figure is the
/// sheet's, which is worked out from it and which is ours, and `lacks`
/// what the sheet does not state, which is filled in nowhere. An item
/// may say its own sizes, and the part in hand is measured before
/// anything is drilled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemKind {
    pub name: &'static str,
    pub about: &'static str,
    /// A round hole's diameter, or a cut-out's width and height.
    pub drill: i32,
    pub cut: Option<[i32; 2]>,
    /// How wide it is behind the panel, across and down.
    pub body: [i32; 2],
    pub behind: i32,
    pub outside: Option<Outside>,
    /// Two screws, one on each side of its middle: how far apart their
    /// holes are, and how wide each is.
    pub ears: Option<[i32; 2]>,
    pub sheet: Option<Source>,
    /// Whether it is put in from behind, so that the face it sits
    /// against is the panel's inside: what it reaches in is then behind
    /// that, and the panel's thickness more from outside.
    pub inside: bool,
    pub said: &'static str,
    pub lacks: &'static str,
}

const DAY: &str = "2026-12-26";

/// ISO 273's clearance holes, read in IS 1821-1987, which is identical
/// with ISO 273-1979: for M3 3.2, 3.4 and 3.6 mm (fine, medium, coarse),
/// for M4 4.3, 4.5 and 4.8 mm.
const ISO_273: Source = Source {
    whose: "ISO 273, as IS 1821-1987 has it",
    part: "clearance holes for bolts and screws",
    page: "https://law.resource.org/pub/in/bis/S01/is.1821.1987.pdf",
    day: DAY,
};
/// An M3 screw's hole beside a part that is screwed on: ISO 273, medium.
const M3_HOLE: i32 = 3_400;

const fn item_kind(
    name: &'static str,
    about: &'static str,
    drill: i32,
    body: [i32; 2],
    behind: i32,
) -> ItemKind {
    ItemKind {
        name,
        about,
        drill,
        cut: None,
        body,
        behind,
        outside: None,
        ears: None,
        sheet: None,
        inside: false,
        said: "",
        lacks: "",
    }
}

pub const ITEM_KINDS: [ItemKind; 17] = [
    ItemKind {
        inside: true,
        outside: round_outside(art::KNOB, "knob"),
        sheet: Some(Source {
            whose: "Taiwan Alpha",
            part: "RV16AF, the 16 mm metal shaft series",
            page: "https://www.taiwanalpha.com/downloads?id=94&target=products",
            day: DAY,
        }),
        said: "the sheet's: the hole for its M7 bush, the hole of 3 mm for its tab 7.8 mm from \
               the shaft, the body, the depth of a single unit (a dual one is 11.5 mm: say \
               `behind`); ours: the knob, 15 mm across",
        lacks: "",
        ..item_kind(
            "control",
            "a 16 mm potentiometer's bush, with a hole for its tab",
            7_500,
            [17_000, 17_000],
            9_100,
        )
    },
    ItemKind {
        inside: true,
        sheet: Some(Source {
            whose: "E-Switch",
            part: "100 series miniature toggle, two poles, 1/4-40 bush, solder lugs",
            page: "https://configured-product-images.s3.amazonaws.com/Datasheets/100.pdf",
            day: DAY,
        }),
        said: "the sheet's: the hole (it draws it with a keyway 0.85 by 0.55 mm, which is not \
               made here), the body; worked out: the depth, its 8.89 mm of body and 3.96 mm of \
               lugs",
        lacks: "its nut and washer, and the thickest panel it takes",
        ..item_kind(
            "switch",
            "a miniature toggle switch's bush",
            6_350,
            [12_700, 11_430],
            12_850,
        )
    },
    // Switchcraft's 11, an open jack, was read too: a body of 19.1 mm
    // and 25.4 mm deep, which does not go beside a supply socket across
    // the end of a pedal's box. This is the slim one that does.
    ItemKind {
        inside: true,
        sheet: Some(Source {
            whose: "Lumberg",
            part: "KLB 3, an enclosed 6.35 mm jack put in from behind",
            page: "https://downloads.lumberg.com/datenblaetter/en/klb3.pdf",
            day: DAY,
        }),
        said: "the sheet's: the hole, the body; worked out: the depth to the ends of its lugs, \
               its 29.5 mm less the 7.5 mm in front of its mounting face. The plug's axis is \
               not in the middle of its body: 0.9 mm off across and 0.7 mm down, which way \
               depending on how it is turned, and that is not in the check",
        lacks: "its nut's thickness and its washer (the nut is 12 mm across its flats), and the \
                thickest panel it takes",
        ..item_kind(
            "jack",
            "a 6.35 mm jack's bush",
            9_200,
            [14_750, 14_600],
            22_000,
        )
    },
    ItemKind {
        outside: round_outside(16_000, "flange"),
        sheet: Some(Source {
            whose: "Lumberg",
            part: "NEB/J 21 C, a 2.1 mm supply socket put in from the front",
            page: "https://downloads.lumberg.com/datenblaetter/en/neb_j21c.pdf",
            day: DAY,
        }),
        said: "the sheet's: the hole, which it draws 12.8 mm with two flats 11.8 mm apart that \
               keep it from turning and a drill does not make, and the flange; worked out: the \
               width behind the panel, the corners of its nut of 14 mm across the flats, and the \
               depth, its 18.3 mm less the 2 mm of its nose (its flange, which is thin, is not \
               taken off)",
        lacks: "its flange's thickness, and the thickest panel it takes",
        ..item_kind(
            "socket",
            "a supply socket for a panel",
            12_800,
            [16_170, 16_170],
            16_300,
        )
    },
    ItemKind {
        inside: true,
        outside: round_outside(16_000, "washer"),
        sheet: Some(Source {
            whose: "Taiwan Alpha",
            part: "SF17020F-0302-21R-L, a footswitch of three poles",
            page: "https://www.taiwanalpha.com/downloads?id=243&target=products",
            day: DAY,
        }),
        said: "the sheet's: the body; worked out: the depth, its 16.7 mm of body and 3 mm of \
               lugs; its older drawing's (97.7.21): the washer, 16 mm across; ours: the hole, \
               12.5 mm for its M12 bush, whose washer has a bore of 12.3 mm",
        lacks: "the hole in the panel, and the thickest panel it takes",
        ..item_kind(
            "footswitch",
            "a footswitch's bush",
            12_500,
            [19_600, 17_000],
            19_700,
        )
    },
    ItemKind {
        outside: round_outside(10_000, "flange"),
        sheet: Some(Source {
            whose: "Bivar",
            part: "MPC5, a holder for a 5 mm LED",
            page: "https://www.bivar.com/parts_content/Datasheets/MPC5XX24VWX-ER.pdf",
            day: DAY,
        }),
        said: "the sheet's: the hole, 0.315 in, and the flange; ours: the width and the depth \
               behind the panel",
        lacks: "its nut's size, how far it reaches in (its drawing does not name that length), \
                and the thickest panel it takes",
        ..item_kind(
            "lamp",
            "a 5 mm LED in its bezel",
            8_000,
            [9_000, 9_000],
            12_000,
        )
    },
    ItemKind {
        ears: Some([28_000, M3_HOLE]),
        sheet: Some(Source {
            whose: "Belton",
            part: "VT9-ST-1, a nine-pin socket on a saddle",
            page: "https://partsconnexion.com/product_images/downloads/BELTON-75293.pdf",
            day: DAY,
        }),
        said: "the sheet's: its screws 28 mm apart, the saddle's width; worked out: the depth, \
               its 8.5 mm of body and 8 mm of tags; ours: the hole, 19 mm for a body of 18.5 mm, \
               and its screws' holes, ISO 273's for M3",
        lacks: "the hole in the chassis, and the saddle's length",
        ..item_kind(
            "tube_noval",
            "a nine-pin tube's socket, with its two screws",
            19_000,
            [23_600, 23_600],
            16_500,
        )
    },
    ItemKind {
        ears: Some([40_000, M3_HOLE]),
        sheet: Some(Source {
            whose: "Belton",
            part: "VT8-ST, an octal socket on a saddle",
            page: "https://partsconnexion.com/product_images/downloads/BELTON-54795.pdf",
            day: DAY,
        }),
        said: "the sheet's: its screws 40 mm apart, the saddle; worked out: the depth, 13.5 mm \
               and 9.3 mm; ours: the hole, 26 mm for a body of 25.4 mm under the saddle, and its \
               screws' holes, ISO 273's for M3",
        lacks: "the hole in the chassis",
        ..item_kind(
            "tube_octal",
            "an octal tube's socket, with its two screws",
            26_000,
            [50_000, 34_000],
            22_800,
        )
    },
    ItemKind {
        cut: Some([28_000, 20_000]),
        outside: Some(Outside {
            size: [48_000, 23_000],
            round: false,
            what: "flange",
        }),
        ears: Some([40_000, 3_500]),
        sheet: Some(Source {
            whose: "Schurter",
            part: "6100-3, an IEC C14 inlet screwed on from the front",
            page: "https://www.schurter.com/en/datasheet/typ_6100-3.pdf",
            day: DAY,
        }),
        said: "the sheet's: the cut-out, with corners of 3 mm at most, its two holes of 3.5 mm \
               40 mm apart, the flange, the depth with solder terminals (23.5 mm with \
               quick-connect ones: say `behind`)",
        lacks: "",
        ..item_kind(
            "mains",
            "a mains inlet (IEC C14), with its two screws",
            0,
            [28_000, 20_000],
            20_500,
        )
    },
    ItemKind {
        outside: round_outside(15_000, "collar"),
        sheet: Some(Source {
            whose: "Schurter",
            part: "FEF 0031.1081, a holder for a 5 by 20 mm fuse",
            page: "https://www.schurter.com/en/datasheet/typ_FEF.pdf",
            day: DAY,
        }),
        said: "the sheet's: the hole, which it draws with a flat 12 mm across that keeps it \
               from turning and a drill does not make, the collar, the width across its nut, \
               the depth with its terminals",
        lacks: "",
        ..item_kind(
            "fuse",
            "a panel fuse holder",
            12_700,
            [16_200, 16_200],
            33_000,
        )
    },
    ItemKind {
        outside: round_outside(9_000, "washer"),
        sheet: Some(ISO_273),
        said: "the standard's: the hole, fine; a washer of 9 mm (ISO 7089, as Fabory lists it); \
               ours: how far the stud reaches in",
        lacks: "",
        ..item_kind("bond", "an M4 earth stud", 4_300, [9_000, 9_000], 6_000)
    },
    ItemKind {
        outside: round_outside(7_000, "washer"),
        sheet: Some(ISO_273),
        said: "the standard's: the hole, fine; a washer of 7 mm (ISO 7089, as Fabory lists it)",
        lacks: "",
        ..item_kind("mount", "an M3 screw", 3_200, [7_000, 7_000], 0)
    },
    item_kind("vent", "holes for air", 4_000, [0, 0], 0),
    item_kind("hole", "a hole", 3_200, [0, 0], 0),
    item_kind("cutout", "a cut-out", 0, [0, 0], 0),
    // Four bolts on the mounting centres its `size` gives, which are its
    // maker's drawing's and nothing's usual: without them it has no
    // holes.
    ItemKind {
        sheet: Some(ISO_273),
        said: "the standard's: its bolts' holes, medium for M4, where the item does not say \
               its drawing's own; its mounting centres are its maker's drawing's, given as \
               `size`",
        lacks: "",
        ..item_kind(
            "transformer",
            "a transformer bolted on above the panel, on its drawing's mounting centres",
            4_500,
            [0, 0],
            0,
        )
    },
    // Stuck on: nothing goes through the panel.
    ItemKind {
        outside: round_outside(13_000, "foot"),
        sheet: Some(Source {
            whose: "Hammond",
            part: "1421T2, a flat round foot that sticks on",
            page: "https://www.hammfg.com/electronics/small-case/accessories/1421-feet",
            day: DAY,
        }),
        said: "the page's: 0.50 in across (13 mm) and 0.14 in tall (4 mm); it has no hole",
        lacks: "",
        ..item_kind("foot", "a foot stuck on under the box", 0, [0, 0], 0)
    },
];

impl ItemKind {
    /// What is known of it and where from, as a command and a tool say
    /// it: every figure with whose it is, and what is not known.
    pub fn text(&self) -> String {
        let said = crate::board::said;
        let mut text = format!("{}: {}\n", self.name, self.about);
        match self.sheet {
            Some(sheet) => {
                text.push_str(&format!(
                    "  as {} {}\n  read on {} from {}\n",
                    sheet.whose, sheet.part, sheet.day, sheet.page
                ));
            }
            None if self.said.is_empty() => {}
            None => text.push_str("  no maker's part\n"),
        }
        match (self.cut, self.drill) {
            (Some([w, h]), _) => {
                text.push_str(&format!("  cut-out: {} by {}\n", said(w), said(h)));
            }
            (None, 0) if self.name == "cutout" => text.push_str("  cut-out: its `size`\n"),
            (None, 0) => text.push_str("  hole: none\n"),
            (None, drill) => text.push_str(&format!("  hole: {}\n", said(drill))),
        }
        if self.name == "control" {
            text.push_str(&format!(
                "  tab's hole: {}, {} to the left of the shaft\n",
                said(TAB_HOLE),
                said(TAB_AWAY)
            ));
        }
        if let Some([apart, hole]) = self.ears {
            text.push_str(&format!(
                "  screws: two holes of {}, {} apart\n",
                said(hole),
                said(apart)
            ));
        }
        if self.body != [0, 0] {
            text.push_str(&format!(
                "  behind the panel: {} by {}, reaching {} in{}\n",
                said(self.body[0]),
                said(self.body[1]),
                said(self.behind),
                if self.inside {
                    " from the panel's inside, against which it sits"
                } else {
                    ""
                }
            ));
        }
        if let Some(outside) = self.outside {
            text.push_str(&format!(
                "  outside the panel: its {}, {}\n",
                outside.what,
                if outside.round {
                    format!("{} across", said(outside.size[0]))
                } else {
                    format!("{} by {}", said(outside.size[0]), said(outside.size[1]))
                }
            ));
        }
        if !self.said.is_empty() {
            text.push_str(&format!("  whose figures: {}\n", self.said));
        }
        if !self.lacks.is_empty() {
            text.push_str(&format!("  not known: {}\n", self.lacks));
        }
        text
    }
}

/// What is known of one kind, or of them all.
pub fn kinds_text(name: Option<&str>) -> Result<String, String> {
    match name {
        Some(name) => item_kind_named(name).map(ItemKind::text).ok_or_else(|| {
            format!(
                "`{name}` is not a kind of thing to place; there are: {}",
                ITEM_KINDS
                    .iter()
                    .map(|kind| kind.name)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }),
        None => Ok(ITEM_KINDS
            .iter()
            .map(ItemKind::text)
            .collect::<Vec<_>>()
            .join("\n")
            + "\nMeasure the part in hand before drilling: an item says its own `drill`, `size`, \
               `body` and `behind` where it differs.\n"),
    }
}

pub fn item_kind_named(name: &str) -> Option<&'static ItemKind> {
    ITEM_KINDS.iter().find(|kind| kind.name == name)
}

/// The box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    /// A standard die-cast box, by its template's name: `125B`.
    Box { name: String },
    /// A tray folded from one sheet: the top and four flanges, open
    /// underneath. An amplifier's chassis.
    Folded { size: [i32; 3], thickness: i32 },
    /// A length of extrusion, closed round its top, bottom and sides,
    /// with a panel at the front and one at the back.
    Extrusion { size: [i32; 3], thickness: i32 },
    /// Six boards: a cabinet of wood or a box of acrylic.
    Cabinet { size: [i32; 3], thickness: i32 },
}

impl Shape {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Box { .. } => "box",
            Self::Folded { .. } => "folded",
            Self::Extrusion { .. } => "extrusion",
            Self::Cabinet { .. } => "cabinet",
        }
    }

    /// Across, from back to front, and high; none for a box no template
    /// is called.
    pub fn size(&self) -> Option<[i32; 3]> {
        match self {
            Self::Box { name } => enclosure_named(name).map(|known| known.outer),
            Self::Folded { size, .. }
            | Self::Extrusion { size, .. }
            | Self::Cabinet { size, .. } => Some(*size),
        }
    }

    pub fn thickness(&self) -> i32 {
        match self {
            // A cast box's wall at its rim, along its sides, as its
            // maker's drawing gives it.
            Self::Box { .. } => self.record().map_or(CAST_WALL, |record| record.wall()[1]),
            Self::Folded { thickness, .. }
            | Self::Extrusion { thickness, .. }
            | Self::Cabinet { thickness, .. } => *thickness,
        }
    }

    /// The maker's record of a standard box: its real inside, its
    /// bosses and its lid's screws. None for a box that is sized here.
    pub fn record(&self) -> Option<&'static BoxRecord> {
        match self {
            Self::Box { name } => box_named(name),
            _ => None,
        }
    }

    /// The panels it has. A folded tray has no bottom.
    pub fn panels(&self) -> &'static [&'static str] {
        match self {
            Self::Folded { .. } => &["top", "front", "back", "left", "right"],
            _ => &PANELS,
        }
    }

    /// A panel's width and height as it is seen.
    pub fn panel(&self, name: &str) -> Option<[i32; 2]> {
        let [x, y, z] = self.size()?;
        if !self.panels().contains(&name) {
            return None;
        }
        Some(match name {
            "top" | "bottom" => [x, y],
            "front" | "back" => [x, z],
            _ => [y, z],
        })
    }

    fn said(&self) -> String {
        let size = self.size().map_or_else(
            || "of no known size".to_owned(),
            |[x, y, z]| {
                let plain = |length| said(length).trim_end_matches(" mm").to_owned();
                format!("{} by {} by {} mm", plain(x), plain(y), plain(z))
            },
        );
        match self {
            Self::Box { name } => format!("a {name} die-cast box, {size}"),
            Self::Folded { thickness, .. } => {
                format!("a tray folded from {} sheet, {size}", said(*thickness))
            }
            Self::Extrusion { thickness, .. } => format!(
                "an extrusion of {} wall with end panels, {size}",
                said(*thickness)
            ),
            Self::Cabinet { thickness, .. } => {
                format!("a cabinet of {} boards, {size}", said(*thickness))
            }
        }
    }
}

/// One thing that comes through a panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// What it is for: a component (`RV1`), a port (`in`), or a name of
    /// its own (`footswitch`, `vent`).
    pub what: String,
    /// One of [`ITEM_KINDS`].
    pub kind: String,
    pub panel: String,
    /// Its middle.
    pub at: [i32; 2],
    /// A round hole's diameter, where it is not its kind's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drill: Option<i32>,
    /// A cut-out's width and height; for a vent, the area its holes are
    /// spread over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[i32; 2]>,
    /// A vent's holes are this far apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<i32>,
    /// How wide it is behind the panel, and how far it reaches in, where
    /// they are not its kind's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<i32>,
    /// How it looks where it stands out of the panel, where that is not
    /// its kind's usual.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finish>,
    /// The knob on a control's shaft, one of [`hardware::KNOBS`]; the
    /// plain one while none is said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knob: Option<String>,
    /// A control's shaft, one of [`hardware::SHAFTS`];
    /// [`hardware::USUAL_SHAFT`] while none is said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaft: Option<String>,
}

/// Where a thing's name is written beside it on its panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Label {
    pub panel: String,
    pub what: String,
    pub text: String,
    /// The middle of its baseline, on the panel.
    pub at: [i32; 2],
    /// The box its letters take: left, top, right, bottom.
    pub about: [i32; 4],
    /// Whether it is clear of every other thing and name, and on the
    /// panel.
    pub clear: bool,
}

/// How tall a name's letters are, and how wide one is taken to be.
pub const LABEL_HEIGHT: i32 = 2_400;
const LABEL_LETTER: i32 = 1_450;
/// How far a name is from what it names.
const LABEL_GAP: i32 = 800;
/// How near two things' outlines on one panel may come: room for a nut
/// and for a line between them on a drawing.
pub const BETWEEN: i32 = 1_000;

fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// One hole to make.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Opening {
    pub panel: String,
    pub what: String,
    pub at: [i32; 2],
    /// A round hole's diameter; 0 for a cut-out.
    pub drill: i32,
    /// A cut-out's width and height.
    pub cut: Option<[i32; 2]>,
}

impl Item {
    fn of_kind(&self) -> &'static ItemKind {
        item_kind_named(&self.kind).unwrap_or(&ITEM_KINDS[13])
    }

    pub fn drill(&self) -> i32 {
        self.drill.unwrap_or(self.of_kind().drill)
    }

    /// Its cut-out's width and height, if it is not a round hole.
    pub fn cut_out(&self) -> Option<[i32; 2]> {
        self.cut()
    }

    fn cut(&self) -> Option<[i32; 2]> {
        match self.kind.as_str() {
            "vent" | "transformer" => None,
            _ => self.size.or(self.of_kind().cut),
        }
    }

    /// A thing of a kind at a place, with everything else as its kind
    /// has it.
    fn bare(what: &str, kind: &str, panel: &str, at: [i32; 2]) -> Self {
        Self {
            what: what.to_owned(),
            kind: kind.to_owned(),
            panel: panel.to_owned(),
            at,
            drill: None,
            size: None,
            pitch: None,
            body: None,
            behind: None,
            finish: None,
            knob: None,
            shaft: None,
        }
    }

    /// From one of a kind to the next where several are set out in a
    /// row, across and down: its outline with its holes or what of it
    /// is outside the panel, whichever is wider, the least there is to
    /// be between two, and the tenth of a millimetre places are
    /// rounded to.
    fn pitch(kind: &str) -> [i32; 2] {
        let item = Self::bare("", kind, "", [0, 0]);
        let [left, top, right, bottom] = item.outline();
        let outside = item.outside().map_or([0, 0], |outside| outside.size);
        [
            (right - left).max(outside[0]) + BETWEEN + 100,
            (bottom - top).max(outside[1]) + BETWEEN + 100,
        ]
    }

    /// How wide it is in the panel's plane, across and down, with what
    /// is behind the panel.
    pub fn footprint(&self) -> [i32; 2] {
        if self.kind == "vent" {
            return self.size.unwrap_or([0, 0]);
        }
        if self.kind == "transformer" {
            // Its bolts' holes: the rest of it is above the panel.
            let drill = self.drill();
            return self
                .size
                .map_or([drill; 2], |[w, h]| [w + drill, h + drill]);
        }
        if self.kind == "foot" {
            // Nothing of it is behind the panel: it is as wide as it is.
            return self
                .of_kind()
                .outside
                .map_or([0, 0], |outside| outside.size);
        }
        let body = self.body.map_or(self.of_kind().body, |body| [body, body]);
        match self.cut() {
            Some([w, h]) => [w.max(body[0]), h.max(body[1])],
            None => {
                let drill = self.drill();
                [drill.max(body[0]), drill.max(body[1])]
            }
        }
    }

    pub fn behind(&self) -> i32 {
        self.behind.unwrap_or(self.of_kind().behind)
    }

    /// How far it reaches in from the panel's outside, through a panel
    /// this thick: a part put in from behind sits against the inside.
    pub fn reach(&self, thickness: i32) -> i32 {
        let behind = self.behind();
        if behind > 0 && self.of_kind().inside {
            behind + thickness
        } else {
            behind
        }
    }

    /// Whether it is its kind's own part: it says no hole of its own.
    fn as_its_kind(&self) -> bool {
        self.drill.is_none() && (self.size.is_none() || self.kind == "transformer")
    }

    /// What lies round its hole on the outside of the panel, where its
    /// kind says: another part's is not known.
    pub fn outside(&self) -> Option<Outside> {
        // A knob is what it is whatever the control under it.
        if let Some(knob) = self.fitted() {
            return round_outside(2 * knob.reach(), "knob");
        }
        self.as_its_kind().then(|| self.of_kind().outside).flatten()
    }

    /// The knob it is said to have, where it is a control and the knob
    /// is one there is.
    pub fn fitted(&self) -> Option<&'static hardware::Knob> {
        (self.kind == "control")
            .then(|| self.knob.as_deref().and_then(hardware::knob))
            .flatten()
    }

    /// How its outside piece is to look: its finish, and what its knob
    /// is made of where the finish does not say.
    pub fn look(&self) -> Option<Finish> {
        let metal = self.fitted().is_some_and(|knob| knob.made_of == "metal");
        match (&self.finish, metal) {
            (Some(finish), true) if finish.made_of.is_none() => Some(Finish {
                made_of: Some("metal".to_owned()),
                ..finish.clone()
            }),
            (None, true) => Some(Finish {
                made_of: Some("metal".to_owned()),
                ..Finish::default()
            }),
            (finish, _) => finish.clone(),
        }
    }

    /// The shaft it has: the one said, or the usual one.
    pub fn shaft_of(&self) -> Option<&'static hardware::Shaft> {
        hardware::shaft(self.shaft.as_deref().unwrap_or(hardware::USUAL_SHAFT))
    }

    /// What is wrong with the knob and the shaft it is said to have.
    fn knob_problem(&self) -> Option<String> {
        if self.kind != "control" {
            return (self.knob.is_some() || self.shaft.is_some()).then(|| {
                format!(
                    "{} is a {}: a knob and a shaft are a control's",
                    self.what, self.kind
                )
            });
        }
        let names = |all: Vec<&str>| all.join(", ");
        let Some(shaft) = self.shaft_of() else {
            return Some(format!(
                "`{}` is not a shaft; there are: {}",
                self.shaft.as_deref().unwrap_or_default(),
                names(hardware::SHAFTS.iter().map(|shaft| shaft.name).collect())
            ));
        };
        let said = self.knob.as_deref()?;
        let Some(knob) = hardware::knob(said) else {
            return Some(format!(
                "`{said}` is not a knob; there are: {}",
                names(hardware::KNOBS.iter().map(|knob| knob.name).collect())
            ));
        };
        knob.fits(shaft)
            .err()
            .map(|why| format!("{}: {why}", self.what))
    }

    /// Where its two screws are, with their hole.
    pub fn ears(&self) -> Option<([[i32; 2]; 2], i32)> {
        let [apart, hole] = self.as_its_kind().then(|| self.of_kind().ears).flatten()?;
        Some((
            [
                [self.at[0] - apart / 2, self.at[1]],
                [self.at[0] + apart / 2, self.at[1]],
            ],
            hole,
        ))
    }

    /// What it takes of its panel, holes and body together: left, top,
    /// right, bottom.
    pub fn outline(&self) -> [i32; 4] {
        let [w, h] = self.footprint();
        let mut about = [
            self.at[0] - w / 2,
            self.at[1] - h / 2,
            self.at[0] + w / 2,
            self.at[1] + h / 2,
        ];
        for opening in self.openings() {
            let [w, h] = opening.cut.unwrap_or([opening.drill; 2]);
            about[0] = about[0].min(opening.at[0] - w / 2);
            about[1] = about[1].min(opening.at[1] - h / 2);
            about[2] = about[2].max(opening.at[0] + w / 2);
            about[3] = about[3].max(opening.at[1] + h / 2);
        }
        about
    }

    /// The holes it is: one, or a vent's many.
    pub fn openings(&self) -> Vec<Opening> {
        let one = |at: [i32; 2], drill: i32, cut: Option<[i32; 2]>| Opening {
            panel: self.panel.clone(),
            what: self.what.clone(),
            at,
            drill,
            cut,
        };
        if self.kind == "transformer" {
            let [w, h] = self.size.unwrap_or([0, 0]);
            return [[-1, -1], [1, -1], [-1, 1], [1, 1]]
                .into_iter()
                .map(|[across, down]| {
                    one(
                        [self.at[0] + across * w / 2, self.at[1] + down * h / 2],
                        self.drill(),
                        None,
                    )
                })
                .collect();
        }
        if self.kind == "foot" {
            return Vec::new();
        }
        if self.kind != "vent" {
            let mut holes = vec![match self.cut() {
                Some(cut) => one(self.at, 0, Some(cut)),
                None => one(self.at, self.drill(), None),
            }];
            // A potentiometer of the kind's own size has a tab that
            // keeps it from turning, and the tab has a hole.
            if self.kind == "control" && self.drill.is_none() {
                holes.push(one([self.at[0] - TAB_AWAY, self.at[1]], TAB_HOLE, None));
            }
            if let Some((places, hole)) = self.ears() {
                holes.extend(places.map(|at| one(at, hole, None)));
            }
            return holes;
        }
        let drill = self.drill();
        let pitch = self.pitch.unwrap_or(drill * 2).max(drill + 500);
        let [w, h] = self.size.unwrap_or([0, 0]);
        let count = |length: i32| ((length - drill).max(0) / pitch) + 1;
        let (across, down) = (count(w), count(h));
        let mut holes = Vec::new();
        for row in 0..down {
            for column in 0..across {
                holes.push(one(
                    [
                        self.at[0] + (2 * column - (across - 1)) * pitch / 2,
                        self.at[1] + (2 * row - (down - 1)) * pitch / 2,
                    ],
                    drill,
                    None,
                ));
            }
        }
        holes
    }
}

/// Words on a panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Legend {
    pub panel: String,
    /// The middle of its baseline.
    pub at: [i32; 2],
    pub text: String,
    /// How tall its letters are; 3 mm if not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
}

/// Where the board sits: under the top, seen from above.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardPlace {
    /// The corner of its outline's rectangle, on the top panel.
    pub at: [i32; 2],
    /// How far under the top's inside its near face is.
    pub under: i32,
    /// How far its tallest part stands from its far face.
    pub tall: i32,
}

/// The room a box leaves a board under its top: the largest rectangle
/// inside the walls that nothing on a panel reaches into, seen from
/// above as the top is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoardRoom {
    /// Its corner, from the top's left and back edges.
    pub at: [i32; 2],
    /// How wide and how long it is.
    pub size: [i32; 2],
    /// How far under the top's inside a board's near face is taken to
    /// be, and how tall its parts: the box's own where it says, ours
    /// where it does not.
    pub under: i32,
    pub tall: i32,
    /// What is behind a panel over the room and was not counted as in
    /// a board's way, since it ends nearer the top than the board's
    /// near face: the board is taken to go under it.
    pub above: Vec<Above>,
}

/// A thing behind a panel that ends nearer the top than a board's near
/// face, and how far under the top's inside it reaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Above {
    pub what: String,
    pub reach: i32,
}

/// What of the things behind the panels is over a board, or over the
/// room of one, and ends nearer the top than its near face; and what to
/// say of them, which is nothing where there are none.
fn above<'a>(
    solids: impl Iterator<Item = (&'a str, Solid)>,
    over: [[i32; 2]; 2],
    near: i32,
    face: i32,
) -> Vec<Above> {
    solids
        .filter(|(_, solid)| {
            solid[2][1] <= near
                && solid[0][0] < over[0][1]
                && over[0][0] < solid[0][1]
                && solid[1][0] < over[1][1]
                && over[1][0] < solid[1][1]
        })
        .map(|(what, solid)| Above {
            what: what.to_owned(),
            reach: solid[2][1] - face,
        })
        .collect()
}

/// What is said of the things that were not counted.
pub fn above_said(above: &[Above], under: i32) -> String {
    if above.is_empty() {
        return String::new();
    }
    format!(
        ". Not counted as in its way, since {} above a board {} under the top: {}; the board \
         is taken to go under {}, and the room {} lugs and wires need is not checked",
        if above.len() == 1 {
            "it ends"
        } else {
            "they end"
        },
        said(under),
        above
            .iter()
            .map(|thing| format!("{} (reaches {})", thing.what, said(thing.reach)))
            .collect::<Vec<_>>()
            .join(", "),
        if above.len() == 1 { "it" } else { "them" },
        if above.len() == 1 { "its" } else { "their" },
    )
}

/// The least a room is across to be one for a board.
const LEAST_ROOM: i32 = 10_000;

/// How far under the face a board hangs, and how tall the parts on it
/// are taken to be, until `board` says. The first is a maker's figure
/// for one part: the shoulders of a 16 mm potentiometer's long pins are
/// 10.7 mm behind the face it sits against (Taiwan Alpha, RV16AF-41),
/// and a board hung by such stands on them. The second is ours, for a
/// can of 11 mm. A footprint has no height and a board no way to say
/// how it is held, so neither follows from the project; `place_all`
/// says both where it sets them.
pub const BOARD_UNDER: i32 = 10_700;
pub const BOARD_TALL: i32 = 12_000;
const BOARD_THICK: i32 = 1_600;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Enclosure {
    pub format: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    /// The catalogue's material it is made of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// One of [`FINISHES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// How much the box shines, one of [`GLOSSES`]; its finish's usual
    /// where none is said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gloss: Option<String>,
    /// Whether it is fed from the mains, where that is not what the
    /// circuit's supplies say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mains: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<BoardPlace>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Item>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legends: Vec<Legend>,
    /// What is printed on its panels.
    #[serde(default, skip_serializing_if = "art::Artwork::is_empty")]
    pub artwork: art::Artwork,
    /// Other artwork for the same box, kept by name to be compared and
    /// taken again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variants: BTreeMap<String, art::Artwork>,
    /// Pictures made for the box that are on no panel until one is
    /// chosen ([`candidate`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<candidate::Candidate>,
    /// The pictures its artwork places, by their names in the project's
    /// `art/`: given by whoever read the project, and never written
    /// into the file.
    #[serde(skip)]
    pub images: BTreeMap<String, std::sync::Arc<Vec<u8>>>,
}

/// One change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum EnclosureOp {
    /// A standard box, by name. What is placed stays where it is.
    Box { name: String },
    /// A box of one's own size: `folded`, `extrusion` or `cabinet`.
    Shape {
        kind: String,
        size: [i32; 3],
        thickness: i32,
    },
    /// What it is made of, and its finish.
    Material {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        finish: Option<String>,
    },
    /// Whether it is fed from the mains; without `powered`, as the
    /// circuit's supplies say.
    Mains {
        #[serde(default)]
        powered: Option<bool>,
    },
    /// Where the board sits under the top; without `at`, nowhere said.
    Board {
        #[serde(default)]
        at: Option<[i32; 2]>,
        #[serde(default)]
        under: Option<i32>,
        #[serde(default)]
        tall: Option<i32>,
    },
    /// Puts something through a panel, or moves what is already there
    /// under that name. Its kind is the circuit's where `what` is a
    /// control, a port, a tube or an LED of it.
    Place {
        what: String,
        panel: String,
        at: [i32; 2],
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        drill: Option<i32>,
        #[serde(default)]
        size: Option<[i32; 2]>,
        #[serde(default)]
        pitch: Option<i32>,
        #[serde(default)]
        body: Option<i32>,
        #[serde(default)]
        behind: Option<i32>,
    },
    /// Places everything of the circuit that is not placed yet, the same
    /// every time for the same box and circuit.
    PlaceAll,
    /// Puts the board and everything place all places back where place
    /// all puts them for the box as it is now, and leaves the rest: for
    /// an enclosure made before its box's figures were its maker's.
    Refit,
    /// Takes something off its panel.
    Remove { what: String },
    /// How a thing looks where it stands out of its panel, or without
    /// `what` the box itself: its colour, what it is made of (a thing's
    /// only: the box's is its `material`) and how much it shines. One
    /// not given is as it was, and `none` is the usual again.
    Finish {
        #[serde(default)]
        what: Option<String>,
        #[serde(default)]
        colour: Option<String>,
        #[serde(default)]
        made_of: Option<String>,
        #[serde(default)]
        gloss: Option<String>,
    },
    /// The knob on a control's shaft, and the shaft: each one of
    /// `daudio enclosure hardware`. One not given is as it was, and
    /// `none` is the usual again. A knob that does not go on the shaft
    /// is refused.
    Knob {
        what: String,
        #[serde(default)]
        knob: Option<String>,
        #[serde(default)]
        shaft: Option<String>,
    },
    /// Words on a panel, new or in place of the same words there.
    Legend {
        panel: String,
        at: [i32; 2],
        text: String,
        #[serde(default)]
        height: Option<i32>,
    },
    /// Takes words off a panel.
    Unlegend { panel: String, text: String },
    /// A mark of the artwork on a panel, new or in place of the one of
    /// that name: words, a scale round a control, a line, a rectangle,
    /// a circle or a graphic.
    Art {
        id: String,
        panel: String,
        #[serde(default)]
        colour: Option<String>,
        mark: art::Drawn,
    },
    /// Takes marks off, by name.
    Unart { ids: Vec<String> },
    /// Moves marks by so much.
    ArtMove { ids: Vec<String>, by: [i32; 2] },
    /// Says of marks that each is a picture that may be cut, or with
    /// `may` false that it is not: one meant to run off its panel or to
    /// lie partly under a knob, a nut or a washer. It is then cut at
    /// the panel's edge wherever it is drawn, and the check says what
    /// of it is cut off or hidden in place of calling it a fault. Only
    /// a graphic, or a rectangle or a circle that is filled.
    ArtCut { ids: Vec<String>, may: bool },
    /// Lines marks up with each other: their `left`, `centre` or `right`
    /// sides, or their `top`, `middle` or `bottom`.
    ArtAlign { ids: Vec<String>, edge: String },
    /// The colour of the box under the artwork and the ink of a mark
    /// that says none; one not given is as it was, and `none` is the
    /// finish's own or the usual ink again.
    ArtColours {
        #[serde(default)]
        colour: Option<String>,
        #[serde(default)]
        ink: Option<String>,
    },
    /// A first design from what is on the panels: a scale round each
    /// control with its name over it, and a title where there is room.
    /// With `font`, the names and the title are in that lettering.
    ArtFirst {
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        font: Option<String>,
    },
    /// A colour by a name, to say in place of `#rrggbb` afterwards.
    /// Given again, everything that was the colour it stood for is the
    /// new one; `none` forgets the name and changes nothing else.
    ArtPalette { name: String, colour: String },
    /// Which marks lie over which: a mark to the `front` of them all, to
    /// the `back`, or one `up` or `down`.
    ArtOrder { id: String, to: String },
    /// Keeps the artwork as it is under a name, beside the one the box
    /// has.
    ArtKeep { name: String },
    /// Makes a kept artwork the box's. The one it had is gone unless it
    /// was kept.
    ArtTake { name: String },
    /// Forgets a kept artwork.
    ArtDrop { name: String },
    /// One painting over several panels of the box at once, unfolded
    /// about its top: a painting on each panel named in `over`, called
    /// `ID-PANEL`, each showing its own part of the one sheet.
    ArtWrap {
        id: String,
        over: Vec<String>,
        view: [i32; 4],
        shapes: Vec<paint::Shape>,
        source: String,
    },
    /// Works on one part of a painting, and on that part of every
    /// painting of the same wrap: moved `by` so much on the panel,
    /// its colours changed (`recolour`: pairs of a colour it has and
    /// the one it gets, or `all` for whatever it has), drawn again from
    /// `shapes`, put in front of or behind the other parts (`to`), or
    /// taken out (`remove`). A part that is not there is made by
    /// `shapes`.
    ArtPart {
        id: String,
        part: String,
        #[serde(default)]
        by: Option<[i32; 2]>,
        #[serde(default)]
        recolour: Option<Vec<[String; 2]>>,
        #[serde(default)]
        shapes: Option<Vec<paint::Shape>>,
        #[serde(default)]
        to: Option<String>,
        #[serde(default)]
        remove: Option<bool>,
    },
    /// What was asked for, kept with the design: their own words, the
    /// subject, the mood, and the family of colour that is to take most
    /// of the painted area. One not given is as it was; `none` forgets
    /// it.
    ArtBrief {
        #[serde(default)]
        said: Option<String>,
        #[serde(default)]
        subject: Option<String>,
        #[serde(default)]
        mood: Option<String>,
        #[serde(default)]
        dominant: Option<String>,
    },
    /// Keeps a picture somebody made as a candidate: on no panel until
    /// it is chosen. Each side's file is one the project has.
    ArtCandidate {
        sides: Vec<candidate::Side>,
        by: String,
        model: String,
        prompt: String,
        made: String,
        #[serde(default)]
        like: Option<String>,
    },
    /// Lays a candidate's picture on its panel as the mark
    /// `generated-PANEL`, in place of the candidate that was chosen
    /// before; with `back`, takes the chosen one off again.
    ArtChoose {
        id: String,
        #[serde(default)]
        back: Option<bool>,
    },
    /// Forgets candidates. One that is on the box stays on it, as a
    /// picture like any other.
    ArtDiscard { ids: Vec<String> },
}

/// An enclosure after a change, put in order and refused if it is then
/// not one that can be written.
fn finish(mut next: Enclosure, said: String) -> Result<(Enclosure, String), String> {
    next.put_in_order();
    match next.problems().into_iter().next() {
        Some(problem) => Err(problem),
        None => Ok((next, said)),
    }
}

/// The names of the operations, as they are written.
pub const OP_NAMES: [&str; 31] = [
    "box",
    "shape",
    "material",
    "mains",
    "board",
    "place",
    "place_all",
    "refit",
    "remove",
    "finish",
    "knob",
    "legend",
    "unlegend",
    "art",
    "unart",
    "art_move",
    "art_cut",
    "art_align",
    "art_colours",
    "art_first",
    "art_palette",
    "art_order",
    "art_keep",
    "art_take",
    "art_drop",
    "art_wrap",
    "art_part",
    "art_brief",
    "art_candidate",
    "art_choose",
    "art_discard",
];

/// Something of the circuit that comes through a panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub what: String,
    pub kind: &'static str,
    /// What it is, in words: "the potentiometer RV1".
    pub said: String,
}

/// A voltage as a supply port writes it.
fn volts(text: &str) -> Option<f64> {
    parse_quantity(text, Unit::Volt)
}

/// Whether a circuit's supplies say it is fed from the mains: one of
/// them is above [`HAZARDOUS`].
pub fn hazardous(circuit: &Circuit) -> bool {
    circuit
        .ports
        .iter()
        .filter(|port| port.kind == "supply")
        .filter_map(|port| port.voltage.as_deref().and_then(volts))
        .any(|volts| volts.abs() > HAZARDOUS)
}

/// A tube's socket, from the package its part's record states, or the
/// usual one of its kind.
fn socket_of(kind: &str, part: Option<&Part>) -> &'static str {
    match part.and_then(|part| part.params.get("package")) {
        Some(package) if package.eq_ignore_ascii_case("octal") => "tube_octal",
        Some(package) if package.eq_ignore_ascii_case("noval") => "tube_noval",
        _ if kind == "triode" => "tube_noval",
        _ => "tube_octal",
    }
}

/// What of a circuit comes through its box: its controls, its inputs and
/// outputs as jacks, its tubes as sockets, its LEDs as lamps, and its
/// low-voltage supply as a socket where it is not fed from the mains.
/// One for each device, in the circuit's order.
pub fn wanted(circuit: &Circuit, catalogue: &[Part], mains: bool) -> Vec<Wanted> {
    let mut found: Vec<Wanted> = Vec::new();
    let mut add = |what: &str, kind: &'static str, said: String| {
        if !found.iter().any(|known| known.what == what) {
            found.push(Wanted {
                what: what.to_owned(),
                kind,
                said,
            });
        }
    };
    for component in &circuit.components {
        let device = split_reference(&component.reference)
            .map_or(component.reference.as_str(), |(device, _)| device);
        let part = component.part.as_deref().and_then(|chosen| {
            catalogue
                .iter()
                .find(|part| part.id.eq_ignore_ascii_case(chosen))
        });
        match component.kind.as_str() {
            "potentiometer" => add(device, "control", format!("the potentiometer {device}")),
            "switch_spst" | "switch_spdt" => add(device, "switch", format!("the switch {device}")),
            "led" => add(device, "lamp", format!("the LED {device}")),
            kind @ ("triode" | "pentode" | "rectifier_tube") => {
                add(device, socket_of(kind, part), format!("the tube {device}"));
            }
            // In what is fed from the mains a transformer is iron on the
            // chassis; in a pedal it is a small thing on the board.
            "transformer" if mains => {
                add(device, "transformer", format!("the transformer {device}"));
            }
            _ => {}
        }
    }
    for port in &circuit.ports {
        match port.kind.as_str() {
            "input" | "output" => add(
                &port.name,
                "jack",
                format!("the {} {}", port.kind, port.name),
            ),
            _ => {}
        }
    }
    // A socket for each supply: one with two rails has two ways in,
    // and whoever feeds both through one connector takes one away.
    if !mains {
        for port in circuit.ports.iter().filter(|port| port.kind == "supply") {
            add(&port.name, "socket", format!("the supply {}", port.name));
        }
    }
    found
}

/// What is left to do, what is wrong, and what the box comes to.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Check {
    /// Work to do: a line each.
    pub left: Vec<String>,
    /// What cannot stay as it is.
    pub faults: Vec<String>,
    /// What to know.
    pub notes: Vec<String>,
    /// Its material without its holes, in grams.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<i64>,
    /// What that much material costs, where its record says, as money
    /// is written, with the currency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    /// Whether the box keeps hum out: none where no material says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screens: Option<bool>,
    pub mains: bool,
}

/// The top of the box as somebody playing it sees it: its size, and
/// what comes through it, each where it is. A page puts the circuit's
/// knobs on it; nothing of the circuit is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Face {
    /// Across and down, in thousandths of a millimetre.
    pub size: [i32; 2],
    pub items: Vec<OnFace>,
}

/// One thing on the top.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OnFace {
    /// A component (`RV1`), a port or a name of its own (`footswitch`).
    pub what: String,
    /// One of [`ITEM_KINDS`].
    pub kind: String,
    /// Its middle, from the top panel's corner.
    pub at: [i32; 2],
    /// How wide its hole is.
    pub drill: i32,
}

/// A box in the enclosure's own space: across, from the back, down from
/// the top.
type Solid = [[i32; 2]; 3];

fn meet(a: &Solid, b: &Solid) -> bool {
    (0..3).all(|axis| a[axis][0] < b[axis][1] && b[axis][0] < a[axis][1])
}

impl Enclosure {
    pub fn new() -> Self {
        Self {
            format: FORMAT,
            ..Self::default()
        }
    }

    /// Reads an `enclosure.json`. Why not, in words.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let read: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if read.format != FORMAT {
            return Err(format!(
                "it is in format {}, and this dreamer-audio reads format {FORMAT}",
                read.format
            ));
        }
        match read.problems().into_iter().next() {
            Some(problem) => Err(problem),
            None => Ok(read),
        }
    }

    /// The one way it is written: the same bytes for the same box.
    pub fn to_json(&self) -> String {
        let mut sorted = self.clone();
        sorted.format = FORMAT;
        sorted.put_in_order();
        let mut text = serde_json::to_string_pretty(&sorted).expect("an enclosure is JSON");
        text.push('\n');
        text
    }

    /// Its items and legends in the order they are written in, so that
    /// the same box is the same however it came to be.
    fn put_in_order(&mut self) {
        let panel = |name: &str| PANELS.iter().position(|known| *known == name);
        self.items.sort_by(|a, b| {
            panel(&a.panel)
                .cmp(&panel(&b.panel))
                .then_with(|| natural_order(&a.what, &b.what))
        });
        self.legends
            .sort_by(|a, b| (&a.panel, a.at, &a.text).cmp(&(&b.panel, b.at, &b.text)));
    }

    /// Refuses a list of marks that names none, or one that is not there.
    fn marks_named(&self, ids: &[String]) -> Result<(), String> {
        if ids.is_empty() {
            return Err("say which marks, by their names".to_owned());
        }
        for id in ids {
            if !self.artwork.marks.iter().any(|mark| &mark.id == id) {
                let known: Vec<&str> = self.artwork.marks.iter().map(|m| m.id.as_str()).collect();
                return Err(if known.is_empty() {
                    format!("there is no mark `{id}`: the box has no artwork")
                } else {
                    format!("there is no mark `{id}`; there are: {}", known.join(", "))
                });
            }
        }
        Ok(())
    }

    /// What cannot be kept, in words: what an operation refuses.
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        match &self.shape {
            Some(Shape::Box { name }) if enclosure_named(name).is_none() => {
                found.push(format!(
                    "there is no box called `{name}`; there are: {}",
                    crate::board::enclosures()
                        .iter()
                        .map(|known| known.name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            Some(
                Shape::Folded { size, thickness }
                | Shape::Extrusion { size, thickness }
                | Shape::Cabinet { size, thickness },
            ) => {
                if size
                    .iter()
                    .any(|length| !(10_000..=2_000_000).contains(length))
                {
                    found.push("a box is from 10 mm to 2 m each way".to_owned());
                }
                if !(300..=50_000).contains(thickness)
                    || size.iter().any(|length| *length <= 4 * thickness)
                {
                    found.push(
                        "a wall is from 0.3 mm to 50 mm thick, and less than a quarter of the box \
                         each way"
                            .to_owned(),
                    );
                }
            }
            _ => {}
        }
        if let Some(finish) = &self.finish
            && !FINISHES.contains(&finish.as_str())
        {
            found.push(format!(
                "`{finish}` is not a finish; there are: {}",
                FINISHES.join(", ")
            ));
        }
        if let Some(gloss) = &self.gloss
            && !GLOSSES.contains(&gloss.as_str())
        {
            found.push(format!(
                "`{gloss}` is not a gloss; there are: {}",
                GLOSSES.join(", ")
            ));
        }
        let name = |text: &str| {
            !text.is_empty() && text.chars().count() <= 40 && !text.chars().any(char::is_control)
        };
        let mut seen: Vec<&str> = Vec::new();
        for item in &self.items {
            if !name(&item.what) {
                found.push("what is placed has a name of at most 40 characters".to_owned());
            }
            if seen.contains(&item.what.as_str()) {
                found.push(format!("{} is placed twice", item.what));
            }
            seen.push(&item.what);
            if let Some(finish) = &item.finish {
                if finish.is_empty() {
                    found.push(format!("the finish of {} says nothing", item.what));
                }
                found.extend(finish.problems(&item.what));
            }
            found.extend(item.knob_problem());
            if item_kind_named(&item.kind).is_none() {
                found.push(format!(
                    "`{}` is not a kind of thing to place; there are: {}",
                    item.kind,
                    ITEM_KINDS
                        .iter()
                        .map(|kind| kind.name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if !PANELS.contains(&item.panel.as_str()) {
                found.push(format!(
                    "`{}` is not a panel; there are: {}",
                    item.panel,
                    PANELS.join(", ")
                ));
            }
            let lengths = [item.drill, item.pitch, item.body, item.behind]
                .into_iter()
                .flatten()
                .chain(item.size.into_iter().flatten());
            if lengths
                .into_iter()
                .any(|length| !(0..=1_000_000).contains(&length))
            {
                found.push(format!("a length of {} is not one", item.what));
            }
            if matches!(item.kind.as_str(), "cutout" | "vent") && item.size.is_none() {
                found.push(format!(
                    "{} is a {} and needs its `size`, across and down",
                    item.what, item.kind
                ));
            }
            if item.kind == "transformer" && item.size.is_none() {
                found.push(format!(
                    "{} is a transformer and needs its `size`: its mounting centres, across \
                     and down, from its maker's drawing",
                    item.what
                ));
            }
        }
        for legend in &self.legends {
            if !name(&legend.text) || !PANELS.contains(&legend.panel.as_str()) {
                found.push("a legend is at most 40 characters on a panel".to_owned());
            }
            if legend
                .height
                .is_some_and(|height| !(1_000..=50_000).contains(&height))
            {
                found.push("a legend's letters are from 1 mm to 50 mm tall".to_owned());
            }
        }
        if let Some(board) = &self.board
            && (board.under < 0 || board.tall < 0)
        {
            found.push("the board is under the top, and its parts stand from it".to_owned());
        }
        found.extend(self.art_problems());
        found.extend(self.candidate_problems());
        for (name, kept) in &self.variants {
            let named = !name.is_empty()
                && name.len() <= 40
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if !named {
                found.push(format!(
                    "a kept artwork's name is letters, digits, `-` and `_`, at most 40: not \
                     `{name}`"
                ));
            }
            let with = Self {
                artwork: kept.clone(),
                variants: BTreeMap::new(),
                ..self.clone()
            };
            found.extend(
                with.art_problems()
                    .into_iter()
                    .map(|problem| format!("in the artwork kept as `{name}`: {problem}")),
            );
        }
        found
    }

    /// Whether it is fed from the mains.
    pub fn is_mains(&self, circuit: &Circuit) -> bool {
        self.mains.unwrap_or_else(|| hazardous(circuit))
    }

    /// Every hole to make.
    pub fn openings(&self) -> Vec<Opening> {
        self.items.iter().flat_map(Item::openings).collect()
    }

    /// Where each thing's name goes: under it, or else above it, to its
    /// right or to its left, on the first side where it is on the panel
    /// and under no other thing and no other name. One with no such side
    /// stays under its thing and is said not to be clear. With `sizes`
    /// the name has its hole's size after it, as a drilling template
    /// writes it. Every view and sheet that writes a name asks here.
    pub fn labels(&self, sizes: bool) -> Vec<Label> {
        let Some(shape) = &self.shape else {
            return Vec::new();
        };
        let mut labels: Vec<Label> = Vec::new();
        for item in &self.items {
            let Some([across, down]) = shape.panel(&item.panel) else {
                continue;
            };
            let text = if sizes {
                let n = |length: i32| {
                    let text = format!("{:.1}", f64::from(length) / 1000.0);
                    text.trim_end_matches('0').trim_end_matches('.').to_owned()
                };
                match item.openings().first().and_then(|opening| opening.cut) {
                    Some([w, h]) => format!("{} {} x {}", item.what, n(w), n(h)),
                    None => format!("{} {}", item.what, n(item.drill())),
                }
            } else {
                item.what.clone()
            };
            let wide = i32::try_from(text.chars().count()).unwrap_or(40) * LABEL_LETTER;
            let [left, top, right, bottom] = item.outline();
            // About its own middle: a potentiometer's is its shaft, not
            // the middle of its two holes.
            let [x, y] = item.at;
            // The box of the letters on each side: below, above, right,
            // left.
            let sides = [
                [
                    x - wide / 2,
                    bottom + LABEL_GAP,
                    x + wide / 2,
                    bottom + LABEL_GAP + LABEL_HEIGHT,
                ],
                [
                    x - wide / 2,
                    top - LABEL_GAP - LABEL_HEIGHT,
                    x + wide / 2,
                    top - LABEL_GAP,
                ],
                [
                    right + LABEL_GAP,
                    y - LABEL_HEIGHT / 2,
                    right + LABEL_GAP + wide,
                    y + LABEL_HEIGHT / 2,
                ],
                [
                    left - LABEL_GAP - wide,
                    y - LABEL_HEIGHT / 2,
                    left - LABEL_GAP,
                    y + LABEL_HEIGHT / 2,
                ],
            ];
            let free = |about: &[i32; 4]| {
                about[0] >= 0
                    && about[1] >= 0
                    && about[2] <= across
                    && about[3] <= down
                    && !self.items.iter().any(|other| {
                        other.panel == item.panel
                            && other.what != item.what
                            && overlap(*about, other.outline())
                    })
                    && !labels
                        .iter()
                        .any(|other| other.panel == item.panel && overlap(*about, other.about))
            };
            let found = sides.iter().find(|side| free(side));
            let about = *found.unwrap_or(&sides[0]);
            labels.push(Label {
                panel: item.panel.clone(),
                what: item.what.clone(),
                text,
                at: [(about[0] + about[2]) / 2, about[3] - LABEL_HEIGHT / 5],
                about,
                clear: found.is_some(),
            });
        }
        labels
    }

    /// Its panels' area together, in square metres: what it has of
    /// outside surface.
    pub fn area(&self) -> Option<f64> {
        let shape = self.shape.as_ref()?;
        shape.size()?;
        Some(
            shape
                .panels()
                .iter()
                .filter_map(|name| shape.panel(name))
                .map(|[w, h]| f64::from(w) * f64::from(h) / 1e12)
                .sum(),
        )
    }

    /// The top panel with what is on it, or none without a box or with
    /// nothing on its top.
    pub fn face(&self) -> Option<Face> {
        let size = self.shape.as_ref()?.panel("top")?;
        let items: Vec<OnFace> = self
            .items
            .iter()
            .filter(|item| item.panel == "top" && item.kind != "vent")
            .map(|item| OnFace {
                what: item.what.clone(),
                kind: item.kind.clone(),
                at: item.at,
                drill: item.drill(),
            })
            .collect();
        (!items.is_empty()).then_some(Face { size, items })
    }

    /// The maker's record of the box, where it is a standard one.
    pub fn record(&self) -> Option<&'static BoxRecord> {
        self.shape.as_ref()?.record()
    }

    /// Where the lid's screws are on the bottom, which is a cast box's
    /// lid; none for a box that is sized here.
    pub fn lid_screws(&self) -> Vec<[i32; 2]> {
        self.record()
            .map(BoxRecord::screw_places)
            .unwrap_or_default()
    }

    /// How wide the lid's hole for a screw is.
    pub fn lid_hole(&self) -> i32 {
        self.record().map_or(0, |record| record.lid_hole)
    }

    /// The room inside it, in cubic metres.
    pub fn volume(&self) -> Option<f64> {
        let shape = self.shape.as_ref()?;
        let wall = 2.0 * f64::from(shape.thickness());
        let inside = shape
            .size()?
            .map(|length| (f64::from(length) - wall).max(0.0) / 1e6);
        Some(inside.iter().product())
    }

    /// The open area of its vents, in square metres.
    pub fn vents(&self) -> f64 {
        self.items
            .iter()
            .filter(|item| item.kind == "vent")
            .flat_map(Item::openings)
            .map(|opening| std::f64::consts::FRAC_PI_4 * (f64::from(opening.drill) / 1e6).powi(2))
            .sum()
    }

    /// What its material weighs, in grams: its panels less their holes,
    /// at the record's density. None where the record states none.
    pub fn grams(&self, material: &Part) -> Option<f64> {
        let shape = self.shape.as_ref()?;
        let mut area = self.area()? * 1e6;
        for opening in self.openings() {
            area -= match opening.cut {
                Some([w, h]) => f64::from(w) * f64::from(h) / 1e6,
                None => std::f64::consts::FRAC_PI_4 * (f64::from(opening.drill) / 1e3).powi(2),
            };
        }
        let cubic_mm = area * f64::from(shape.thickness()) / 1e3;
        Some(cubic_mm * material.number("density")? / 1e6)
    }

    /// The catalogue's material it is made of.
    pub fn material_of<'a>(&self, catalogue: &'a [Part]) -> Option<&'a Part> {
        let chosen = self.material.as_deref()?;
        catalogue
            .iter()
            .find(|part| part.kind == MATERIAL && part.id.eq_ignore_ascii_case(chosen))
    }

    /// The kind of thing `what` is, by the circuit.
    fn kind_by(circuit: &Circuit, catalogue: &[Part], what: &str) -> Option<&'static str> {
        // Either way it is fed: a supply's socket is one where it is
        // asked for by name.
        wanted(circuit, catalogue, false)
            .into_iter()
            .find(|known| known.what == what)
            .map(|known| known.kind)
    }

    /// The enclosure after one change, and what the change did. Refused
    /// is only what cannot be: a box there is none of, a panel the box
    /// has not. A thing over the edge or in another's way is work left.
    pub fn changed_by(
        &self,
        circuit: &Circuit,
        board: Option<&Board>,
        catalogue: &[Part],
        op: &EnclosureOp,
    ) -> Result<(Self, String), String> {
        let mut next = self.clone();
        next.format = FORMAT;
        let said = match op {
            EnclosureOp::Box { name } => {
                let known = enclosure_named(name).ok_or_else(|| {
                    format!(
                        "there is no box called `{name}`; there are: {}",
                        crate::board::enclosures()
                            .iter()
                            .map(|known| known.name)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })?;
                next.shape = Some(Shape::Box {
                    name: known.name.to_owned(),
                });
                format!("the box is {}", next.shape.as_ref().expect("set").said())
            }
            EnclosureOp::Shape {
                kind,
                size,
                thickness,
            } => {
                let (size, thickness) = (*size, *thickness);
                next.shape = Some(match kind.as_str() {
                    "folded" => Shape::Folded { size, thickness },
                    "extrusion" => Shape::Extrusion { size, thickness },
                    "cabinet" => Shape::Cabinet { size, thickness },
                    other => {
                        return Err(format!(
                            "`{other}` is not a shape to size: folded, extrusion or cabinet; a \
                             standard box is chosen by name"
                        ));
                    }
                });
                format!("the box is {}", next.shape.as_ref().expect("set").said())
            }
            EnclosureOp::Material { id, finish } => {
                if let Some(id) = id {
                    let found = catalogue
                        .iter()
                        .find(|part| part.id.eq_ignore_ascii_case(id))
                        .ok_or_else(|| format!("the catalogue has no part `{id}`"))?;
                    if found.kind != MATERIAL {
                        return Err(format!("{} is a {}, not a material", found.id, found.kind));
                    }
                    next.material = Some(found.id.clone());
                }
                if let Some(finish) = finish {
                    next.finish = Some(finish.clone());
                }
                if id.is_none() && finish.is_none() {
                    next.material = None;
                    next.finish = None;
                    "the box is of no material yet".to_owned()
                } else {
                    format!(
                        "the box is of {}{}",
                        next.material.as_deref().unwrap_or("no material yet"),
                        next.finish
                            .as_ref()
                            .map_or_else(String::new, |finish| format!(", {finish}"))
                    )
                }
            }
            EnclosureOp::Mains { powered } => {
                next.mains = *powered;
                match powered {
                    Some(true) => "it is fed from the mains".to_owned(),
                    Some(false) => "it is not fed from the mains".to_owned(),
                    None => "whether it is fed from the mains is as the supplies say".to_owned(),
                }
            }
            EnclosureOp::Board { at, under, tall } => match at {
                Some(at) => {
                    let had = next.board;
                    next.board = Some(BoardPlace {
                        at: *at,
                        under: under.or(had.map(|had| had.under)).unwrap_or(BOARD_UNDER),
                        tall: tall.or(had.map(|had| had.tall)).unwrap_or(BOARD_TALL),
                    });
                    format!(
                        "the board is {} from the left and {} from the back, {} under the top",
                        said(at[0]),
                        said(at[1]),
                        said(next.board.expect("set").under)
                    )
                }
                None => {
                    next.board = None;
                    "where the board sits is not said".to_owned()
                }
            },
            EnclosureOp::Place {
                what,
                panel,
                at,
                kind,
                drill,
                size,
                pitch,
                body,
                behind,
            } => {
                let shape = next
                    .shape
                    .as_ref()
                    .ok_or("there is no box yet: choose one, or size one")?;
                if shape.panel(panel).is_none() {
                    return Err(format!(
                        "the box has no panel `{panel}`; it has: {}",
                        shape.panels().join(", ")
                    ));
                }
                let had = next.items.iter().position(|item| &item.what == what);
                let kind = match (kind, had) {
                    (Some(kind), _) => kind.clone(),
                    (None, Some(had)) => next.items[had].kind.clone(),
                    (None, None) => Self::kind_by(circuit, catalogue, what)
                        .ok_or_else(|| {
                            format!(
                                "{what} is no control, port, tube or LED of the circuit: say \
                                 its `kind`, one of {}",
                                ITEM_KINDS
                                    .iter()
                                    .map(|kind| kind.name)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        })?
                        .to_owned(),
                };
                let before = had.map(|had| next.items.remove(had));
                let keep = |new: &Option<i32>, old: fn(&Item) -> Option<i32>| {
                    new.or(before.as_ref().and_then(old))
                };
                let item = Item {
                    what: what.clone(),
                    kind,
                    panel: panel.clone(),
                    at: *at,
                    drill: keep(drill, |item| item.drill),
                    size: size.or(before.as_ref().and_then(|item| item.size)),
                    pitch: keep(pitch, |item| item.pitch),
                    body: keep(body, |item| item.body),
                    behind: keep(behind, |item| item.behind),
                    finish: before.as_ref().and_then(|item| item.finish.clone()),
                    knob: before.as_ref().and_then(|item| item.knob.clone()),
                    shaft: before.as_ref().and_then(|item| item.shaft.clone()),
                };
                let did = format!(
                    "{what} is on the {panel}, {} from its left and {} from its top",
                    said(at[0]),
                    said(at[1])
                );
                next.items.push(item);
                did
            }
            EnclosureOp::PlaceAll => {
                let had = next.board;
                let placed = next.place_all(circuit, board, catalogue)?;
                let mut text = if placed.is_empty() {
                    "everything of the circuit was placed already".to_owned()
                } else {
                    format!("placed {}", placed.join(", "))
                };
                // Where the board hangs and how tall it stands are
                // ours until they are said: nothing of a board says them.
                if let (None, Some(place)) = (had, next.board) {
                    let _ = write!(
                        text,
                        "; the board is taken to hang {} under the top, as one does that stands \
                         on the long pins of 16 mm potentiometers, and its parts to stand {} from \
                         it, which is ours: `board` with `under` and `tall` says what yours does",
                        said(place.under),
                        said(place.tall)
                    );
                }
                text
            }
            EnclosureOp::Refit => {
                let mut fresh = Enclosure {
                    items: Vec::new(),
                    board: None,
                    ..next.clone()
                };
                fresh.place_all(circuit, board, catalogue)?;
                let mut moved = Vec::new();
                for placed in &fresh.items {
                    match next.items.iter_mut().find(|item| item.what == placed.what) {
                        Some(item) => {
                            if item.panel != placed.panel || item.at != placed.at {
                                item.panel.clone_from(&placed.panel);
                                item.at = placed.at;
                                moved.push(placed.what.clone());
                            }
                        }
                        None => {
                            next.items.push(placed.clone());
                            moved.push(placed.what.clone());
                        }
                    }
                }
                if let Some(place) = fresh.board
                    && next.board.map(|had| had.at) != Some(place.at)
                {
                    let had = next.board;
                    next.board = Some(BoardPlace {
                        at: place.at,
                        under: had.map_or(place.under, |had| had.under),
                        tall: had.map_or(place.tall, |had| had.tall),
                    });
                    moved.push("the board".to_owned());
                }
                if moved.is_empty() {
                    "everything is where place all puts it already".to_owned()
                } else {
                    format!("put {} where place all puts them now", moved.join(", "))
                }
            }
            EnclosureOp::Remove { what } => {
                let before = next.items.len();
                next.items.retain(|item| &item.what != what);
                if next.items.len() == before {
                    return Err(format!("{what} is not placed"));
                }
                format!("{what} is off its panel")
            }
            EnclosureOp::Finish {
                what,
                colour,
                made_of,
                gloss,
            } => {
                if colour.is_none() && made_of.is_none() && gloss.is_none() {
                    return Err(
                        "say a `colour`, what it is `made_of`, a `gloss`, or several; \
                                `none` is the usual again"
                            .to_owned(),
                    );
                }
                // One given is taken, `none` is the usual again.
                let taken =
                    |given: &Option<String>, kept: &mut Option<String>| match given.as_deref() {
                        None => {}
                        Some("none") => *kept = None,
                        Some(given) => *kept = Some(given.to_ascii_lowercase()),
                    };
                match what {
                    None => {
                        if made_of.is_some() {
                            return Err("what the box is made of is its `material`: say \
                                        `made_of` of a thing on it"
                                .to_owned());
                        }
                        taken(colour, &mut next.artwork.colour);
                        taken(gloss, &mut next.gloss);
                        format!(
                            "the box is {}, {}",
                            next.artwork.colour.as_deref().unwrap_or("its usual colour"),
                            next.gloss.as_deref().unwrap_or("as shiny as its finish is")
                        )
                    }
                    Some(what) => {
                        let wall = next.shape.as_ref().map_or(0, Shape::thickness);
                        let item = next
                            .items
                            .iter_mut()
                            .find(|item| &item.what == what)
                            .ok_or_else(|| format!("{what} is not placed"))?;
                        if solid::face_of(item, wall).is_none() {
                            return Err(format!(
                                "{what} is a {}, of which nothing stands out of its panel to \
                                 finish",
                                item.kind
                            ));
                        }
                        let mut finish = item.finish.clone().unwrap_or_default();
                        taken(colour, &mut finish.colour);
                        taken(made_of, &mut finish.made_of);
                        taken(gloss, &mut finish.gloss);
                        let did = if finish.is_empty() {
                            format!("{what} looks as its kind usually does")
                        } else {
                            format!("{what} is {}", finish.said())
                        };
                        item.finish = (!finish.is_empty()).then_some(finish);
                        did
                    }
                }
            }
            EnclosureOp::Knob { what, knob, shaft } => {
                if knob.is_none() && shaft.is_none() {
                    return Err(
                        "say a `knob`, a `shaft`, or both; `none` is the usual again".to_owned(),
                    );
                }
                let item = next
                    .items
                    .iter_mut()
                    .find(|item| &item.what == what)
                    .ok_or_else(|| format!("{what} is not placed"))?;
                if item.kind != "control" {
                    return Err(format!(
                        "{what} is a {}: a knob goes on a control's shaft",
                        item.kind
                    ));
                }
                let taken =
                    |given: &Option<String>, kept: &mut Option<String>| match given.as_deref() {
                        None => {}
                        Some("none") => *kept = None,
                        Some(given) => *kept = Some(given.to_ascii_lowercase()),
                    };
                taken(knob, &mut item.knob);
                taken(shaft, &mut item.shaft);
                if let Some(problem) = item.knob_problem() {
                    return Err(problem);
                }
                let on = item.shaft_of().map_or("", |shaft| shaft.name);
                match item.fitted() {
                    Some(knob) => format!(
                        "{what} has the `{}` knob on its {on} shaft{}",
                        knob.name,
                        knob.fits(item.shaft_of().unwrap_or(&hardware::SHAFTS[0]))
                            .ok()
                            .flatten()
                            .map_or_else(String::new, |note| format!(": {note}"))
                    ),
                    None => format!("{what} has a plain knob on its {on} shaft"),
                }
            }
            EnclosureOp::Legend {
                panel,
                at,
                text,
                height,
            } => {
                let shape = next.shape.as_ref().ok_or("there is no box yet")?;
                if shape.panel(panel).is_none() {
                    return Err(format!(
                        "the box has no panel `{panel}`; it has: {}",
                        shape.panels().join(", ")
                    ));
                }
                next.legends
                    .retain(|legend| !(&legend.panel == panel && &legend.text == text));
                next.legends.push(Legend {
                    panel: panel.clone(),
                    at: *at,
                    text: text.clone(),
                    height: *height,
                });
                format!("`{text}` is written on the {panel}")
            }
            EnclosureOp::Unlegend { panel, text } => {
                let before = next.legends.len();
                next.legends
                    .retain(|legend| !(&legend.panel == panel && &legend.text == text));
                if next.legends.len() == before {
                    return Err(format!("`{text}` is not written on the {panel}"));
                }
                format!("`{text}` is off the {panel}")
            }
            EnclosureOp::Art {
                id,
                panel,
                colour,
                mark,
            } => {
                let shape = next.shape.as_ref().ok_or("there is no box yet")?;
                shape.panel_or_refuse(panel)?;
                if let art::Drawn::Scale { what, .. } = mark
                    && !next
                        .items
                        .iter()
                        .any(|item| &item.what == what && &item.panel == panel)
                {
                    return Err(format!(
                        "a scale goes round something on its panel, and {what} is not on the \
                         {panel}"
                    ));
                }
                // A colour may be a name of the palette: what is written
                // is the colour it stands for.
                let colour = match colour {
                    Some(given) => Some(next.artwork.hue(given)?).filter(|hue| hue != "none"),
                    None => None,
                };
                let mut mark = mark.clone();
                if let art::Drawn::Gradient { to, .. } = &mut mark {
                    *to = next.artwork.hue(to)?;
                }
                if let art::Drawn::Image { file, .. } = &mark
                    && !next.images.contains_key(file)
                {
                    return Err(format!(
                        "the picture {file} is not in the project's `art/`: an image is \
                         brought in with `daudio enclosure art image`"
                    ));
                }
                let made = art::Mark {
                    id: id.clone(),
                    panel: panel.clone(),
                    colour,
                    // What was said of the mark of this name stays said
                    // of it, where its new kind can be that.
                    may_be_cut: mark.may_be_cut()
                        && next
                            .artwork
                            .marks
                            .iter()
                            .any(|known| &known.id == id && known.may_be_cut),
                    mark: mark.clone(),
                };
                let kind = mark.kind();
                // A new ground goes under everything that is no ground,
                // and a gradient, which lets nothing through, under the
                // other grounds too.
                if mark.is_ground() && !next.artwork.marks.iter().any(|known| &known.id == id) {
                    let under = if mark.covers() {
                        0
                    } else {
                        next.artwork
                            .marks
                            .iter()
                            .position(|known| !known.mark.is_ground())
                            .unwrap_or(next.artwork.marks.len())
                    };
                    next.artwork.marks.insert(under, made);
                    return finish(
                        next,
                        format!("the {kind} `{id}` is on the {panel}, under the rest"),
                    );
                }
                // In place of the one of that name, where it was among
                // the others; or over them all.
                match next.artwork.marks.iter_mut().find(|known| &known.id == id) {
                    Some(known) => {
                        *known = made;
                        format!("the {kind} `{id}` on the {panel} is changed")
                    }
                    None => {
                        next.artwork.marks.push(made);
                        format!("the {kind} `{id}` is on the {panel}")
                    }
                }
            }
            EnclosureOp::Unart { ids } => {
                next.marks_named(ids)?;
                next.artwork.marks.retain(|mark| !ids.contains(&mark.id));
                format!("off the box: {}", ids.join(", "))
            }
            EnclosureOp::ArtMove { ids, by } => {
                next.marks_named(ids)?;
                for mark in &mut next.artwork.marks {
                    if ids.contains(&mark.id) {
                        mark.moved(*by)?;
                    }
                }
                format!(
                    "moved {} across and {} down: {}",
                    said(by[0]),
                    said(by[1]),
                    ids.join(", ")
                )
            }
            EnclosureOp::ArtCut { ids, may } => {
                next.marks_named(ids)?;
                for mark in &mut next.artwork.marks {
                    if !ids.contains(&mark.id) {
                        continue;
                    }
                    if *may && !mark.mark.may_be_cut() {
                        let kind = mark.mark.kind();
                        return Err(format!(
                            "the mark `{}` is {} {kind}, which is not a picture that may be \
                             cut: a graphic is, and a rectangle or a circle that is filled",
                            mark.id,
                            if kind == "image" { "an" } else { "a" }
                        ));
                    }
                    mark.may_be_cut = *may;
                }
                if *may {
                    format!(
                        "may be cut by the panel's edge and lie partly under what is on the \
                         panel: {}",
                        ids.join(", ")
                    )
                } else {
                    format!(
                        "to be whole, clear of the edge and of what is on the panel: {}",
                        ids.join(", ")
                    )
                }
            }
            EnclosureOp::ArtAlign { ids, edge } => {
                next.marks_named(ids)?;
                let Some(which) = art::EDGES.iter().position(|known| known == edge) else {
                    return Err(format!(
                        "marks are lined up by: {}; not `{edge}`",
                        art::EDGES.join(", ")
                    ));
                };
                if ids.len() < 2 {
                    return Err("lining up takes two marks or more".to_owned());
                }
                let mut bounds = Vec::new();
                for id in ids {
                    let mark = next
                        .artwork
                        .marks
                        .iter()
                        .find(|mark| &mark.id == id)
                        .expect("named");
                    let found = next
                        .mark_bounds(mark)
                        .ok_or_else(|| format!("the scale `{id}` is round nothing on its panel"))?;
                    bounds.push(found);
                }
                // Where each one's side is, and where they all go: to
                // the outermost for a side, the middle of them all for
                // the middle.
                let of = |b: &[i32; 4]| match which {
                    0 => b[0],
                    1 => (b[0] + b[2]) / 2,
                    2 => b[2],
                    3 => b[1],
                    4 => (b[1] + b[3]) / 2,
                    _ => b[3],
                };
                let all: Vec<i32> = bounds.iter().map(of).collect();
                let (least, most) = (
                    *all.iter().min().expect("two or more"),
                    *all.iter().max().expect("two or more"),
                );
                let to = match which {
                    0 | 3 => least,
                    2 | 5 => most,
                    _ => (least + most) / 2,
                };
                for (id, was) in ids.iter().zip(&all) {
                    let by = if which < 3 {
                        [to - was, 0]
                    } else {
                        [0, to - was]
                    };
                    let mark = next
                        .artwork
                        .marks
                        .iter_mut()
                        .find(|mark| &mark.id == id)
                        .expect("named");
                    if by != [0, 0] {
                        mark.moved(by)?;
                    }
                }
                format!("lined up by their {edge}: {}", ids.join(", "))
            }
            EnclosureOp::ArtColours { colour, ink } => {
                if colour.is_none() && ink.is_none() {
                    return Err("say the box's `colour`, the `ink`, or both".to_owned());
                }
                let mut told = Vec::new();
                let hues = next.artwork.clone();
                for (name, given, kept) in [
                    ("the box", colour, &mut next.artwork.colour),
                    ("the ink", ink, &mut next.artwork.ink),
                ] {
                    match given.as_deref() {
                        None => {}
                        Some("none") => {
                            *kept = None;
                            told.push(format!("{name} is its usual colour"));
                        }
                        Some(given) => {
                            let hue = hues.hue(given)?;
                            told.push(format!("{name} is {hue}"));
                            *kept = Some(hue);
                        }
                    }
                }
                told.join(", ")
            }
            EnclosureOp::ArtFirst { title, font } => {
                let made = next.art_first(circuit, title.as_deref(), font.as_deref())?;
                let names: Vec<String> = made.iter().map(|mark| mark.id.clone()).collect();
                let scales = made
                    .iter()
                    .any(|mark| matches!(mark.mark, art::Drawn::Scale { .. }));
                next.artwork.marks.retain(|mark| !names.contains(&mark.id));
                next.artwork.marks.extend(made);
                let mut text = format!("a first design: {}", names.join(", "));
                if scales {
                    let _ = write!(
                        text,
                        "; each scale is marked {} and {} at its ends, ours: the circuit gives a \
                         control a name and no range; `art` with the scale's `from` and `to` \
                         says others",
                        art::SCALE_ENDS[0],
                        art::SCALE_ENDS[1]
                    );
                }
                text
            }
            EnclosureOp::ArtPalette { name, colour } => {
                let name = name.to_ascii_lowercase();
                let colour = colour.to_ascii_lowercase();
                if colour == "none" {
                    if next.artwork.palette.remove(&name).is_none() {
                        return Err(format!("the palette has no `{name}`"));
                    }
                    format!("the palette has no `{name}` any more; nothing else is changed")
                } else {
                    if !art::is_colour(&colour) {
                        return Err(format!(
                            "a colour of the palette is written as `#rrggbb`: not `{colour}`"
                        ));
                    }
                    let art = &mut next.artwork;
                    match art.palette.insert(name.clone(), colour.clone()) {
                        Some(was) if was != colour => {
                            // What was that colour is the new one.
                            let mut changed = 0;
                            let mut turn = |kept: &mut String| {
                                if *kept == was {
                                    kept.clone_from(&colour);
                                    changed += 1;
                                }
                            };
                            for kept in [&mut art.colour, &mut art.ink].into_iter().flatten() {
                                turn(kept);
                            }
                            for mark in &mut art.marks {
                                if let Some(kept) = &mut mark.colour {
                                    turn(kept);
                                }
                                if let art::Drawn::Gradient { to, .. } = &mut mark.mark {
                                    turn(to);
                                }
                            }
                            format!(
                                "`{name}` is {colour}, where it was {was}: {changed} of the \
                                 artwork's colours changed with it"
                            )
                        }
                        _ => format!("`{name}` is {colour}"),
                    }
                }
            }
            EnclosureOp::ArtOrder { id, to } => {
                next.marks_named(std::slice::from_ref(id))?;
                let marks = &mut next.artwork.marks;
                let at = marks.iter().position(|mark| &mark.id == id).expect("named");
                let last = marks.len() - 1;
                let goes = match to.as_str() {
                    "front" => last,
                    "back" => 0,
                    "up" => (at + 1).min(last),
                    "down" => at.saturating_sub(1),
                    _ => {
                        return Err(format!(
                            "a mark goes to the `front`, to the `back`, `up` or `down`: not \
                             `{to}`"
                        ));
                    }
                };
                let mark = marks.remove(at);
                marks.insert(goes, mark);
                format!(
                    "from the back: {}",
                    marks
                        .iter()
                        .map(|mark| mark.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
            EnclosureOp::ArtKeep { name } => {
                if next.artwork.is_empty() {
                    return Err("there is no artwork to keep".to_owned());
                }
                let again = next
                    .variants
                    .insert(name.clone(), next.artwork.clone())
                    .is_some();
                format!(
                    "the artwork is kept as `{name}`{}",
                    if again {
                        ", in place of the one that was"
                    } else {
                        ""
                    }
                )
            }
            EnclosureOp::ArtTake { name } => {
                let taken = next.variant(name)?.clone();
                let lost = !next.artwork.is_empty()
                    && !next.variants.values().any(|kept| *kept == next.artwork);
                next.artwork = taken;
                format!(
                    "the box has the artwork kept as `{name}`{}",
                    if lost {
                        "; the one it had was kept under no name, and is gone"
                    } else {
                        ""
                    }
                )
            }
            EnclosureOp::ArtDrop { name } => {
                next.variant(name)?;
                next.variants.remove(name);
                format!("the artwork kept as `{name}` is forgotten")
            }
            EnclosureOp::ArtWrap {
                id,
                over,
                view,
                shapes,
                source,
            } => {
                let placed = next.wrap(*view, over)?;
                let mut names = Vec::new();
                for (index, (panel, window, turn)) in placed.into_iter().enumerate() {
                    let name = format!("{id}-{panel}");
                    next.artwork.marks.retain(|mark| mark.id != name);
                    next.artwork.marks.insert(
                        index,
                        art::Mark {
                            may_be_cut: false,
                            id: name.clone(),
                            panel,
                            colour: None,
                            mark: art::Drawn::Painting {
                                view: *view,
                                window: Some(window),
                                turn: Some(turn).filter(|turn| *turn != 0),
                                shapes: shapes.clone(),
                                source: source.clone(),
                            },
                        },
                    );
                    names.push(name);
                }
                format!(
                    "one painting of {} shapes wraps the box, under the rest: {}",
                    shapes.len(),
                    names.join(", ")
                )
            }
            EnclosureOp::ArtPart {
                id,
                part,
                by,
                recolour,
                shapes,
                to,
                remove,
            } => {
                if !paint::is_part(part) {
                    return Err(format!(
                        "a part's name is letters, digits, `-` and `_`, at most 40: not `{part}`"
                    ));
                }
                // The painting of that name, or every side of the wrap
                // of that name.
                let sides: Vec<String> = next
                    .artwork
                    .marks
                    .iter()
                    .filter(|mark| matches!(mark.mark, art::Drawn::Painting { .. }))
                    .filter(|mark| {
                        &mark.id == id
                            || mark
                                .id
                                .strip_prefix(id.as_str())
                                .and_then(|rest| rest.strip_prefix('-'))
                                .is_some_and(|panel| panel == mark.panel)
                    })
                    .map(|mark| mark.id.clone())
                    .collect();
                if sides.is_empty() {
                    let known: Vec<&str> = next
                        .artwork
                        .marks
                        .iter()
                        .filter(|mark| matches!(mark.mark, art::Drawn::Painting { .. }))
                        .map(|mark| mark.id.as_str())
                        .collect();
                    return Err(if known.is_empty() {
                        format!("there is no painting `{id}`: the box has none")
                    } else {
                        format!(
                            "there is no painting `{id}`; there are: {}",
                            known.join(", ")
                        )
                    });
                }
                if let Some(to) = to
                    && !matches!(to.as_str(), "front" | "back")
                {
                    return Err(format!(
                        "a part goes to the `front` of the others or to the `back`: not `{to}`"
                    ));
                }
                let pairs: Vec<(Option<String>, String)> = match recolour {
                    None => Vec::new(),
                    Some(pairs) => pairs
                        .iter()
                        .map(|[from, to]| {
                            let from = if from == "all" {
                                None
                            } else {
                                Some(next.artwork.hue(from)?)
                            };
                            let to = next.artwork.hue(to)?;
                            if to == "none" {
                                return Err(
                                    "a part is recoloured to a colour: not `none`".to_owned()
                                );
                            }
                            Ok((from, to))
                        })
                        .collect::<Result<_, String>>()?,
                };
                if by.is_none()
                    && pairs.is_empty()
                    && shapes.is_none()
                    && to.is_none()
                    && *remove != Some(true)
                {
                    return Err(
                        "say what to do with the part: `by`, `recolour`, `shapes`, `to` or \
                         `remove`"
                            .to_owned(),
                    );
                }
                let mut told: Vec<String> = Vec::new();
                for (index, side) in sides.iter().enumerate() {
                    let size = next
                        .artwork
                        .marks
                        .iter()
                        .find(|mark| &mark.id == side)
                        .and_then(|mark| next.shape.as_ref()?.panel(&mark.panel))
                        .ok_or("there is no box yet")?;
                    let mark = next
                        .artwork
                        .marks
                        .iter_mut()
                        .find(|mark| &mark.id == side)
                        .expect("found above");
                    let art::Drawn::Painting {
                        view,
                        window,
                        turn,
                        shapes: kept,
                        ..
                    } = &mut mark.mark
                    else {
                        unreachable!("only paintings are sides")
                    };
                    let of_part =
                        |shape: &paint::Shape| shape.part.as_deref() == Some(part.as_str());
                    let had = kept.iter().filter(|shape| of_part(shape)).count();
                    if had == 0 && shapes.is_none() {
                        let mut names: Vec<&str> = Vec::new();
                        for shape in kept.iter() {
                            if let Some(name) = shape.part.as_deref()
                                && !names.contains(&name)
                            {
                                names.push(name);
                            }
                        }
                        return Err(if names.is_empty() {
                            format!(
                                "the painting `{side}` has no parts: its file had no group with an `id`"
                            )
                        } else {
                            format!(
                                "the painting `{side}` has no part `{part}`; it has: {}",
                                names.join(", ")
                            )
                        });
                    }
                    let first = index == 0;
                    if *remove == Some(true) {
                        kept.retain(|shape| !of_part(shape));
                        if kept.is_empty() {
                            return Err(format!(
                                "`{part}` is all there is of the painting `{side}`: take the \
                                 painting off with `unart`"
                            ));
                        }
                        if first {
                            told.push(format!("the part `{part}` is taken out, {had} shapes"));
                        }
                        continue;
                    }
                    if let Some(drawn) = shapes {
                        if drawn.is_empty() {
                            return Err(
                                "a part is drawn again from shapes: there are none".to_owned()
                            );
                        }
                        let at = kept.iter().position(&of_part).unwrap_or(kept.len());
                        kept.retain(|shape| !of_part(shape));
                        let at = at.min(kept.len());
                        let named = drawn.iter().map(|shape| paint::Shape {
                            part: Some(part.clone()),
                            ..shape.clone()
                        });
                        kept.splice(at..at, named);
                        if first {
                            told.push(if had == 0 {
                                format!(
                                    "the part `{part}` is new, {} shapes, in front",
                                    drawn.len()
                                )
                            } else {
                                format!(
                                    "the part `{part}` is drawn again: {} shapes where there \
                                     were {had}",
                                    drawn.len()
                                )
                            });
                        }
                    }
                    if let Some(by) = by {
                        // So far on the panel is so far on the sheet,
                        // turned back as the side is turned.
                        let seen = window.unwrap_or(*view);
                        let quarter = turn.unwrap_or(0).rem_euclid(360);
                        let [across, down] = if quarter % 180 == 0 {
                            size
                        } else {
                            [size[1], size[0]]
                        };
                        let per = (f64::from(seen[2]) / f64::from(across))
                            .min(f64::from(seen[3]) / f64::from(down))
                            / 1000.0;
                        let [x, y] = by.map(f64::from);
                        let on_sheet = match quarter {
                            90 => [y, -x],
                            180 => [-x, -y],
                            270 => [-y, x],
                            _ => [x, y],
                        }
                        .map(|length| length * per);
                        for shape in kept.iter_mut().filter(|shape| of_part(shape)) {
                            shape.d = paint::moved(&shape.d, on_sheet)?;
                        }
                        if first {
                            told.push(format!(
                                "the part `{part}` is moved {} across and {} down",
                                said(by[0]),
                                said(by[1])
                            ));
                        }
                    }
                    if !pairs.is_empty() {
                        let mut changed = 0;
                        for shape in kept.iter_mut().filter(|shape| of_part(shape)) {
                            for slot in [&mut shape.fill, &mut shape.stroke].into_iter().flatten() {
                                if let Some((_, to)) = pairs
                                    .iter()
                                    .find(|(from, _)| from.as_ref().is_none_or(|from| from == slot))
                                    && slot != to
                                {
                                    slot.clone_from(to);
                                    changed += 1;
                                }
                            }
                        }
                        if first {
                            told.push(format!(
                                "{changed} of the colours of the part `{part}` are changed"
                            ));
                        }
                    }
                    if let Some(to) = to {
                        let (mut part_shapes, rest): (Vec<_>, Vec<_>) = std::mem::take(kept)
                            .into_iter()
                            .partition(|shape| of_part(shape));
                        *kept = if to == "front" {
                            let mut all = rest;
                            all.append(&mut part_shapes);
                            all
                        } else {
                            part_shapes.extend(rest);
                            part_shapes
                        };
                        if first {
                            told.push(format!(
                                "the part `{part}` is {} the other parts",
                                if to == "front" {
                                    "in front of"
                                } else {
                                    "behind"
                                }
                            ));
                        }
                    }
                }
                format!(
                    "in {}: {}",
                    if sides.len() == 1 {
                        format!("the painting `{}`", sides[0])
                    } else {
                        format!("the {} sides of the painting `{id}`", sides.len())
                    },
                    told.join("; ")
                )
            }
            EnclosureOp::ArtBrief {
                said: words,
                subject,
                mood,
                dominant,
            } => {
                let mut brief = next.artwork.brief.clone().unwrap_or_default();
                let mut told = Vec::new();
                for (name, given, kept) in [
                    ("what was said", words, &mut brief.said),
                    ("the subject", subject, &mut brief.subject),
                    ("the mood", mood, &mut brief.mood),
                    ("the dominant colour", dominant, &mut brief.dominant),
                ] {
                    match given.as_deref() {
                        None => {}
                        Some("none") => {
                            *kept = None;
                            told.push(format!("{name} is forgotten"));
                        }
                        Some(given) => {
                            *kept = Some(given.trim().to_owned());
                            told.push(format!("{name}: {}", given.trim()));
                        }
                    }
                }
                if told.is_empty() {
                    return Err(
                        "say what was asked for: `said`, `subject`, `mood` or `dominant`"
                            .to_owned(),
                    );
                }
                next.artwork.brief = Some(brief).filter(|brief| !brief.is_empty());
                format!("the brief: {}", told.join("; "))
            }
            EnclosureOp::ArtCandidate {
                sides,
                by,
                model,
                prompt,
                made,
                like,
            } => {
                let shape = next.shape.as_ref().ok_or("there is no box yet")?;
                for side in sides {
                    shape.panel_or_refuse(&side.panel)?;
                    if !next.images.contains_key(&side.file) {
                        return Err(format!(
                            "the picture {} is not among the project's: a candidate is \
                             kept by `daudio enclosure art generate`",
                            side.file
                        ));
                    }
                }
                if next.candidates.len() >= candidate::MOST {
                    return Err(format!(
                        "the box keeps {} candidates already, and that is the most, a limit \
                         of ours: discard one first (`daudio enclosure art discard`)",
                        candidate::MOST
                    ));
                }
                let kept = candidate::Candidate {
                    id: next.next_candidate(),
                    sides: sides.clone(),
                    by: by.clone(),
                    model: model.clone(),
                    prompt: prompt.clone(),
                    made: made.clone(),
                    like: like.clone(),
                };
                let told = format!(
                    "kept as the candidate {} for {}, by {}: on no panel until it is chosen",
                    kept.id,
                    kept.of(),
                    kept.maker()
                );
                next.candidates.push(kept);
                told
            }
            EnclosureOp::ArtChoose { id, back } => {
                if back.unwrap_or(false) {
                    let chosen = next.candidate(id)?.clone();
                    if !next.is_chosen(&chosen) {
                        return Err(format!(
                            "the candidate {id} is not the one on the box: there is nothing to \
                             take off"
                        ));
                    }
                    let names: Vec<String> = chosen
                        .sides
                        .iter()
                        .map(|side| candidate::mark_of(&side.panel))
                        .collect();
                    next.artwork.marks.retain(|mark| !names.contains(&mark.id));
                    format!(
                        "the candidate {id} is off {} again, and stays a candidate",
                        chosen.of()
                    )
                } else {
                    next.with_chosen(id)?
                }
            }
            EnclosureOp::ArtDiscard { ids } => {
                if ids.is_empty() {
                    return Err("say which candidates, by their names: g1".to_owned());
                }
                let mut told = Vec::new();
                for id in ids {
                    let known = next.candidate(id)?.clone();
                    told.push(if next.is_chosen(&known) {
                        format!("{id} (its picture stays on {})", known.of())
                    } else {
                        id.clone()
                    });
                    next.candidates.retain(|kept| &kept.id != id);
                }
                format!(
                    "no longer candidates: {}; a picture that is on the box stays with the \
                     project, the others are removed",
                    told.join(", ")
                )
            }
        };
        finish(next, said)
    }

    /// A kept artwork, or why not.
    pub fn variant(&self, name: &str) -> Result<&art::Artwork, String> {
        self.variants.get(name).ok_or_else(|| {
            if self.variants.is_empty() {
                format!("no artwork is kept as `{name}`: none is kept (`art_keep`)")
            } else {
                format!(
                    "no artwork is kept as `{name}`; there are: {}",
                    self.variants.keys().cloned().collect::<Vec<_>>().join(", ")
                )
            }
        })
    }

    /// The same box with a kept artwork in place of its own.
    pub fn with_variant(&self, name: &str) -> Result<Self, String> {
        Ok(Self {
            artwork: self.variant(name)?.clone(),
            ..self.clone()
        })
    }

    /// How one artwork differs from another, each by its name; the
    /// box's own where none is said.
    pub fn art_differs(
        &self,
        one: Option<&str>,
        other: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let of = |name: Option<&str>| match name {
            Some(name) => self.variant(name),
            None => Ok(&self.artwork),
        };
        let called = |name: Option<&str>| {
            name.map_or_else(|| "the box's".to_owned(), |name| format!("`{name}`"))
        };
        let (a, b) = (of(one)?, of(other)?);
        let (an, bn) = (called(one), called(other));
        let mut found = Vec::new();
        for (what, x, y) in [
            ("the box's colour", &a.colour, &b.colour),
            ("the ink", &a.ink, &b.ink),
        ] {
            if x != y {
                let said = |colour: &Option<String>| {
                    colour.clone().unwrap_or_else(|| "the usual".to_owned())
                };
                found.push(format!("{what}: {} in {an}, {} in {bn}", said(x), said(y)));
            }
        }
        if a.palette != b.palette {
            found.push(format!(
                "the palettes differ: {an} has {}, {bn} has {}",
                a.palette.len(),
                b.palette.len()
            ));
        }
        for mark in &a.marks {
            match b.marks.iter().find(|known| known.id == mark.id) {
                None => found.push(format!(
                    "only in {an}: the {} `{}` on the {}",
                    mark.mark.kind(),
                    mark.id,
                    mark.panel
                )),
                Some(known) if known != mark => {
                    found.push(format!("differs: the {} `{}`", mark.mark.kind(), mark.id))
                }
                Some(_) => {}
            }
        }
        for mark in &b.marks {
            if !a.marks.iter().any(|known| known.id == mark.id) {
                found.push(format!(
                    "only in {bn}: the {} `{}` on the {}",
                    mark.mark.kind(),
                    mark.id,
                    mark.panel
                ));
            }
        }
        let order = |art: &art::Artwork, with: &art::Artwork| -> Vec<String> {
            art.marks
                .iter()
                .filter(|mark| with.marks.iter().any(|known| known.id == mark.id))
                .map(|mark| mark.id.clone())
                .collect()
        };
        if order(a, b) != order(b, a) {
            found.push("the marks they share lie in another order".to_owned());
        }
        Ok(found)
    }

    /// Places what of the circuit is not placed. In a standard box the
    /// controls come through the top where the board has them, or where
    /// its template would; the jacks and the supply through the back; a
    /// footswitch and a lamp are added, as a pedal has them. In a box of
    /// one's own size the controls are in a row across the front, the
    /// input before them, the tubes in a row on the top, and what faces
    /// the back in a row there.
    fn place_all(
        &mut self,
        circuit: &Circuit,
        board: Option<&Board>,
        catalogue: &[Part],
    ) -> Result<Vec<String>, String> {
        let shape = self
            .shape
            .clone()
            .ok_or("there is no box yet: choose one, or size one")?;
        let [x, y, z] = shape.size().ok_or("the box has no known size")?;
        let mains = self.is_mains(circuit);
        let mut want = wanted(circuit, catalogue, mains);
        let tenth = |length: i32| length / 100 * 100;
        let mut places: Vec<(String, &'static str, &'static str, [i32; 2])> = Vec::new();
        if let Shape::Box { name } = &shape {
            let known = enclosure_named(name).ok_or("there is no such box")?;
            // The board's own holes, where it is laid out for this box:
            // through its place in the box, where that is said.
            let corner = self.board.map_or(known.board_at, |place| place.at);
            let on_board: BTreeMap<String, ([i32; 2], i32)> = board
                .filter(|board| {
                    board
                        .enclosure
                        .as_deref()
                        .is_some_and(|its| its.eq_ignore_ascii_case(name))
                })
                .map(|board| board.through_face(corner))
                .into_iter()
                .flatten()
                .map(|(what, at, drill)| (what, (at, drill)))
                .collect();
            let through_top: Vec<&Wanted> = want
                .iter()
                .filter(|wanted| matches!(wanted.kind, "control" | "switch"))
                .collect();
            let usual = known.controls(through_top.len());
            for (index, wanted) in through_top.iter().enumerate() {
                let at = on_board.get(&wanted.what).map_or_else(
                    || {
                        // Seen from outside, the board is seen from its
                        // back.
                        [
                            known.board_at[0] + known.board[0] - usual[index][0],
                            known.board_at[1] + usual[index][1],
                        ]
                    },
                    |(at, _)| *at,
                );
                places.push((wanted.what.clone(), wanted.kind, "top", at));
            }
            let mut lamps: Vec<String> = want
                .iter()
                .filter(|wanted| wanted.kind == "lamp")
                .map(|wanted| wanted.what.clone())
                .collect();
            // A footswitch and the lamp that says the circuit is in are
            // a pedal's: a bypass is between one input and one output,
            // and nothing fed from the mains is switched by a foot. Any
            // other circuit in a standard box gets neither; whoever
            // wants one adds it (`add`).
            let count = |kind: &str| {
                circuit
                    .ports
                    .iter()
                    .filter(|port| port.kind == kind)
                    .count()
            };
            let bypassed = !mains && count("input") == 1 && count("output") == 1;
            if lamps.is_empty() && bypassed {
                lamps.push("lamp".to_owned());
            }
            let under = crate::board::lamps_across(
                known.board[0],
                known.board[1],
                through_top.len(),
                lamps.len(),
            );
            for (lamp, under) in lamps.into_iter().zip(under) {
                let at = on_board.get(&lamp).map_or(
                    [
                        known.board_at[0] + known.board[0] - under[0],
                        known.board_at[1] + under[1],
                    ],
                    |(at, _)| *at,
                );
                places.push((lamp, "lamp", "top", at));
            }
            if bypassed {
                places.push((
                    "footswitch".to_owned(),
                    "footswitch",
                    "top",
                    [x / 2, y - 20_000],
                ));
            }
            // Seen from above the input is on the right, as a pedal has
            // it; seen from behind that is the left.
            let jacks = |kind: &str| -> Vec<String> {
                circuit
                    .ports
                    .iter()
                    .filter(|port| port.kind == kind)
                    .map(|port| port.name.clone())
                    .collect()
            };
            let (inputs, outputs) = (jacks("input"), jacks("output"));
            let sockets: Vec<String> = want
                .iter()
                .filter(|wanted| wanted.kind == "socket")
                .map(|wanted| wanted.what.clone())
                .collect();
            let pedal = inputs.len() <= 1 && outputs.len() <= 1 && sockets.len() <= 1;
            match known.end_jacks() {
                // A pedal's end: a jack towards each side and the
                // socket between them.
                Some(from_side) if pedal => {
                    for name in &inputs {
                        places.push((name.clone(), "jack", "back", [from_side, z / 2]));
                    }
                    for name in &outputs {
                        places.push((name.clone(), "jack", "back", [x - from_side, z / 2]));
                    }
                    for name in &sockets {
                        places.push((name.clone(), "socket", "back", [x / 2, z / 2]));
                    }
                }
                // More of a kind than a pedal has: all of them across
                // the end, each in the middle of its share of the
                // width, the inputs, then the supplies, then the
                // outputs. Whether they have room there is the check's
                // to say.
                Some(_) => {
                    let across: Vec<(&String, &'static str)> = inputs
                        .iter()
                        .map(|name| (name, "jack"))
                        .chain(sockets.iter().map(|name| (name, "socket")))
                        .chain(outputs.iter().map(|name| (name, "jack")))
                        .collect();
                    let count = across.len() as i32;
                    for (index, (name, kind)) in across.into_iter().enumerate() {
                        let at = [tenth((2 * index as i32 + 1) * x / (2 * count)), z / 2];
                        places.push((name.clone(), kind, "back", at));
                    }
                }
                // Too narrow for three across: the jacks through the
                // sides, under the board's end, a second of a kind
                // beside the first; the sockets about the middle of the
                // end.
                None => {
                    // From one to the next of its kind: what the kind
                    // takes of a panel, and the least between two.
                    let (jack, socket) = (Item::pitch("jack")[0], Item::pitch("socket")[0]);
                    for (index, name) in inputs.iter().enumerate() {
                        let at = [38_000 - index as i32 * jack, z / 2 + 3_000];
                        places.push((name.clone(), "jack", "right", at));
                    }
                    for (index, name) in outputs.iter().enumerate() {
                        let at = [y - 38_000 + index as i32 * jack, z / 2 + 3_000];
                        places.push((name.clone(), "jack", "left", at));
                    }
                    for (index, name) in sockets.iter().enumerate() {
                        let off = (2 * index as i32 + 1 - sockets.len() as i32) * socket / 2;
                        places.push((name.clone(), "socket", "back", [tenth(x / 2 + off), z / 2]));
                    }
                }
            }
            // The tubes in a row across the middle, each in its share
            // of the width.
            let tubes: Vec<&Wanted> = want
                .iter()
                .filter(|wanted| wanted.kind.starts_with("tube"))
                .collect();
            for (index, wanted) in tubes.iter().enumerate() {
                let across = tenth(x * (index as i32 + 1) / (tubes.len() as i32 + 1));
                places.push((wanted.what.clone(), wanted.kind, "top", [across, y / 2]));
            }
            if self.board.is_none() {
                self.board = Some(BoardPlace {
                    at: known.board_at,
                    under: BOARD_UNDER,
                    tall: BOARD_TALL,
                });
            }
        } else {
            if mains {
                for (what, kind) in [("mains", "mains"), ("fuse", "fuse"), ("earth", "bond")] {
                    want.push(Wanted {
                        what: what.to_owned(),
                        kind,
                        said: String::new(),
                    });
                }
                if !want.iter().any(|wanted| wanted.kind == "lamp") {
                    want.push(Wanted {
                        what: "lamp".to_owned(),
                        kind: "lamp",
                        said: String::new(),
                    });
                }
            }
            let is_input = |what: &str| {
                circuit
                    .ports
                    .iter()
                    .any(|port| port.kind == "input" && port.name == what)
            };
            // Across the front: the input, the controls, the lamp.
            let rank = |wanted: &Wanted| match wanted.kind {
                "jack" if is_input(&wanted.what) => Some(0),
                "control" | "switch" => Some(1),
                "lamp" => Some(2),
                _ => None,
            };
            let mut front: Vec<&Wanted> = want.iter().filter(|w| rank(w).is_some()).collect();
            front.sort_by_key(|wanted| rank(wanted));
            // Across the back, seen from behind: the mains, its fuse and
            // the earth, the supply, then the outputs.
            let behind = |wanted: &Wanted| match wanted.kind {
                "mains" => Some(0),
                "fuse" => Some(1),
                "bond" => Some(2),
                "socket" => Some(3),
                "jack" if !is_input(&wanted.what) => Some(4),
                _ => None,
            };
            let mut back: Vec<&Wanted> = want.iter().filter(|w| behind(w).is_some()).collect();
            back.sort_by_key(|wanted| behind(wanted));
            let tubes: Vec<&Wanted> = want
                .iter()
                .filter(|wanted| wanted.kind.starts_with("tube"))
                .collect();
            // In one row at `middle` where the panel is wide enough for
            // them all; in as many rows as that takes where it is not,
            // each with its share of the panel's height. Whether the
            // rows themselves have room is the check's to say.
            let row = |things: &[&Wanted],
                       panel: &'static str,
                       [across, down]: [i32; 2],
                       middle: i32,
                       places: &mut Vec<_>| {
                let count = things.len() as i32;
                let widest = things
                    .iter()
                    .map(|wanted| Item::pitch(wanted.kind)[0])
                    .max();
                let in_a_row = widest.map_or(1, |widest| (across / widest.max(1)).max(1));
                let rows = ((count + in_a_row - 1) / in_a_row).max(1);
                let each = (count + rows - 1) / rows;
                for (index, wanted) in things.iter().enumerate() {
                    let index = index as i32;
                    let (which, at) = (index / each, index % each);
                    let here = each.min(count - which * each);
                    let at = [
                        tenth((2 * at + 1) * across / (2 * here)),
                        if rows == 1 {
                            tenth(middle)
                        } else {
                            tenth((2 * which + 1) * down / (2 * rows))
                        },
                    ];
                    places.push((wanted.what.clone(), wanted.kind, panel, at));
                }
            };
            row(&front, "front", [x, z], z / 2, &mut places);
            row(&back, "back", [x, z], z / 2, &mut places);
            // A third of the way from the back, where the heat goes up
            // behind the controls.
            row(&tubes, "top", [x, y], y / 3, &mut places);
        }
        let mut placed = Vec::new();
        for (what, kind, panel, at) in places {
            if self.items.iter().any(|item| item.what == what) {
                continue;
            }
            self.items.push(Item::bare(&what, kind, panel, at));
            placed.push(what);
        }
        Ok(placed)
    }

    /// Where an item is in the box's own space, with what is behind the
    /// panel.
    fn solid(&self, item: &Item) -> Option<Solid> {
        let [x, y, z] = self.shape.as_ref()?.size()?;
        let [w, h] = item.footprint();
        let (u, v) = (item.at[0], item.at[1]);
        let deep = item.reach(self.shape.as_ref()?.thickness());
        let span = |middle: i32, width: i32| [middle - width / 2, middle + width / 2];
        Some(match item.panel.as_str() {
            "top" => [span(u, w), span(v, h), [0, deep]],
            "bottom" => [span(x - u, w), span(v, h), [z - deep, z]],
            "front" => [span(u, w), [y - deep, y], span(v, h)],
            "back" => [span(x - u, w), [0, deep], span(v, h)],
            "left" => [[0, deep], span(u, w), span(v, h)],
            "right" => [[x - deep, x], span(y - u, w), span(v, h)],
            _ => return None,
        })
    }

    /// Whether a part is soldered to the board and comes through a panel
    /// from there: such a thing is the board's own, and not in its way.
    fn is_on_board(board: Option<&Board>, what: &str) -> bool {
        board.is_some_and(|board| {
            board.parts.iter().any(|placed| {
                matches!(placed.key(), Some(Key::Part(name)) if name == what)
                    && board
                        .footprint(&placed.footprint)
                        .is_some_and(|footprint| footprint.panel.is_some())
            })
        })
    }

    /// Where a board may be inside the walls at the depth its near face
    /// is, with the clearance: left, right, back, front. A cast box is
    /// narrower at its floor than at its rim.
    fn inside_at(&self, depth: i32) -> Option<[i32; 4]> {
        let shape = self.shape.as_ref()?;
        let [x, y, _] = shape.size()?;
        Some(match shape.record() {
            Some(record) => {
                let [long_in, wide_in] = record.inside_at(depth - record.floor);
                [
                    (x - wide_in) / 2 + CLEARANCE,
                    (x + wide_in) / 2 - CLEARANCE,
                    (y - long_in) / 2 + CLEARANCE,
                    (y + long_in) / 2 - CLEARANCE,
                ]
            }
            None => {
                let inside = shape.thickness() + CLEARANCE;
                [inside, x - inside, inside, y - inside]
            }
        })
    }

    /// The room the box leaves a board: the largest rectangle inside the
    /// walls, with the clearance, that nothing on a panel reaches into
    /// where the board and its parts would be. What is soldered to
    /// `board` and comes through a panel is not in its way. The board is
    /// taken to hang as far under the top and to stand as tall as the
    /// box says its board does, and as ours are where it says neither.
    /// None for a box of no size, or one with no room of a centimetre.
    pub fn board_room(&self, board: Option<&Board>) -> Option<BoardRoom> {
        let shape = self.shape.as_ref()?;
        let face = shape
            .record()
            .map_or(shape.thickness(), |record| record.floor);
        let (under, tall) = self
            .board
            .map_or((BOARD_UNDER, BOARD_TALL), |place| (place.under, place.tall));
        let deep = [face + under, face + under + BOARD_THICK + tall];
        let [left, right, back, front] = self.inside_at(deep[0])?;
        // What is in the way, each with the clearance about it.
        let solids: Vec<(&str, Solid)> = self
            .items
            .iter()
            .filter(|item| item.behind() > 0 && !Self::is_on_board(board, &item.what))
            .filter_map(|item| Some((item.what.as_str(), self.solid(item)?)))
            .collect();
        let mut blocks: Vec<[i32; 4]> = solids
            .iter()
            .map(|(_, solid)| solid)
            .filter(|solid| solid[2][0] < deep[1] && deep[0] < solid[2][1])
            .map(|solid| {
                [
                    solid[0][0] - CLEARANCE,
                    solid[0][1] + CLEARANCE,
                    solid[1][0] - CLEARANCE,
                    solid[1][1] + CLEARANCE,
                ]
            })
            .filter(|block| {
                block[0] < right && left < block[1] && block[2] < front && back < block[3]
            })
            .collect();
        blocks.sort_unstable();
        // A largest rectangle has each side on a wall or on a block.
        let mut across = vec![left, right];
        for block in &blocks {
            across.extend([block[0], block[1]]);
        }
        across.retain(|x| (left..=right).contains(x));
        across.sort_unstable();
        across.dedup();
        let mut best: Option<([i32; 4], i64)> = None;
        for (index, &from) in across.iter().enumerate() {
            for &to in &across[index + 1..] {
                if to - from < LEAST_ROOM {
                    continue;
                }
                // The blocks that stand in this strip, from the back.
                let mut spans: Vec<[i32; 2]> = blocks
                    .iter()
                    .filter(|block| block[0] < to && from < block[1])
                    .map(|block| [block[2], block[3]])
                    .collect();
                spans.sort_unstable();
                let mut free = back;
                for [starts, ends] in spans.into_iter().chain([[front, front]]) {
                    let until = starts.min(front);
                    let area = i64::from(to - from) * i64::from(until - free);
                    if until - free >= LEAST_ROOM && best.is_none_or(|(_, most)| area > most) {
                        best = Some(([from, to, free, until], area));
                    }
                    free = free.max(ends);
                }
            }
        }
        let ([from, to, free, until], _) = best?;
        Some(BoardRoom {
            at: [from, free],
            size: [to - from, until - free],
            under,
            tall,
            above: above(
                solids.into_iter(),
                [[from, to], [free, until]],
                deep[0],
                face,
            ),
        })
    }

    /// What is left to do and what is wrong, with what the box comes to.
    pub fn check(&self, circuit: &Circuit, board: Option<&Board>, catalogue: &[Part]) -> Check {
        let mains = self.is_mains(circuit);
        let mut check = Check {
            mains,
            ..Check::default()
        };
        let Some(shape) = &self.shape else {
            check
                .left
                .push("there is no box yet: choose a standard one, or size one".to_owned());
            return check;
        };
        let Some([x, y, z]) = shape.size() else {
            check.faults.push("the box has no known size".to_owned());
            return check;
        };
        let wall = shape.thickness();
        // A standard box as its maker draws it: how thick its face is,
        // and the bosses in its corners that the lid's screws go into,
        // from the face to the rim.
        let record = shape.record();
        let face = record.map_or(wall, |record| record.floor);
        let bosses: Vec<Solid> = record
            .and_then(|record| Some((record, record.boss()?)))
            .map(|(record, [long, wide])| {
                let (side, end) = (
                    (x - record.inside_rim[1]) / 2,
                    (y - record.inside_rim[0]) / 2,
                );
                let deep = [record.floor, record.floor + record.inside_height];
                let mut all = Vec::new();
                for across in [[side, side + wide], [x - side - wide, x - side]] {
                    for along in [[end, end + long], [y - end - long, y - end]] {
                        all.push([across, along, deep]);
                    }
                }
                all
            })
            .unwrap_or_default();

        // What of the circuit is not through a panel, and what is
        // through one for something the circuit no longer has.
        let want = wanted(circuit, catalogue, mains);
        for wanted in &want {
            if !self.items.iter().any(|item| item.what == wanted.what) {
                check.left.push(if wanted.kind == "transformer" {
                    format!(
                        "{} is not bolted to any panel: place it as a `transformer`, with the \
                         mounting centres of its maker's drawing as its size",
                        wanted.said
                    )
                } else {
                    format!("{} is not through any panel", wanted.said)
                });
            }
        }
        // Whatever the circuit could bring, fed from the mains or not.
        let mut every = wanted(circuit, catalogue, false);
        every.extend(wanted(circuit, catalogue, true));
        for item in &self.items {
            let of_circuit = matches!(
                item.kind.as_str(),
                "control" | "switch" | "jack" | "tube_noval" | "tube_octal" | "transformer"
            );
            if of_circuit && !every.iter().any(|wanted| wanted.what == item.what) {
                check.left.push(format!(
                    "{} is on the {} and the circuit has no such thing",
                    item.what, item.panel
                ));
            }
        }

        // Each thing on its panel, clear of the walls behind it.
        for item in &self.items {
            let Some([across, down]) = shape.panel(&item.panel) else {
                check.faults.push(format!(
                    "{} is on the {}, which this box has not",
                    item.what, item.panel
                ));
                continue;
            };
            if item.kind == "foot" {
                // Nothing of it is behind the panel.
                continue;
            }
            let [w, h] = item.footprint();
            // Behind a cast box's face the walls are where its floor
            // ends, further in than at the rim.
            let (side, end) = match record {
                Some(record) if item.panel == "top" => (
                    (across - record.inside_floor[1]) / 2,
                    (down - record.inside_floor[0]) / 2,
                ),
                _ => (wall, wall),
            };
            let room = |at: i32, width: i32, length: i32, wall: i32| {
                at - width / 2 >= wall && at + width / 2 <= length - wall
            };
            let wall = side.max(end);
            if !room(item.at[0], w, across, side) || !room(item.at[1], h, down, end) {
                check.faults.push(format!(
                    "{} is too near the edge of the {}: it is {} wide behind the panel, and the \
                     wall is {}",
                    item.what,
                    item.panel,
                    said(w.max(h)),
                    said(wall)
                ));
            }
        }
        // No two in each other's way, on one panel or round a corner.
        let mut solids: Vec<(&Item, Solid)> = self
            .items
            .iter()
            .filter_map(|item| Some((item, self.solid(item)?)))
            .collect();
        // In the order they are written in, so that the same box says
        // the same thing however it came to be.
        let panel = |name: &str| PANELS.iter().position(|known| *known == name);
        solids.sort_by(|(a, _), (b, _)| {
            panel(&a.panel)
                .cmp(&panel(&b.panel))
                .then_with(|| natural_order(&a.what, &b.what))
        });
        for (index, (one, first)) in solids.iter().enumerate() {
            for (other, second) in &solids[index + 1..] {
                if meet(first, second) {
                    check.faults.push(if one.panel == other.panel {
                        format!(
                            "{} and {} are in each other's way on the {}",
                            one.what, other.what, one.panel
                        )
                    } else {
                        format!(
                            "{} on the {} and {} on the {} meet behind the panels",
                            one.what, one.panel, other.what, other.panel
                        )
                    });
                }
            }
        }

        // Nothing that reaches into the box where a boss is.
        for (item, body) in &solids {
            if item.behind() > 0 && bosses.iter().any(|boss| meet(boss, body)) {
                check.faults.push(format!(
                    "{} on the {} meets a corner boss of the lid's screws behind the panel",
                    item.what, item.panel
                ));
            }
        }

        // Two outlines on one panel that meet or all but meet, where
        // nothing behind the panel is in the way.
        for (index, one) in self.items.iter().enumerate() {
            for other in &self.items[index + 1..] {
                if one.panel != other.panel
                    || one.kind == "vent"
                    || other.kind == "vent"
                    || shape.panel(&one.panel).is_none()
                {
                    continue;
                }
                let (a, b) = (one.outline(), other.outline());
                let near = [
                    a[0] - BETWEEN,
                    a[1] - BETWEEN,
                    a[2] + BETWEEN,
                    a[3] + BETWEEN,
                ];
                if overlap(near, b) && !overlap(a, b) {
                    check.faults.push(format!(
                        "{} and {} are nearer than {} on the {}: their outlines all but touch",
                        one.what,
                        other.what,
                        said(BETWEEN),
                        one.panel
                    ));
                }
            }
        }
        // What lies on the outside of a panel: a knob against its
        // neighbour's, a washer or a flange over the panel's edge.
        let outside: Vec<(&Item, Outside)> = self
            .items
            .iter()
            .filter(|item| shape.panel(&item.panel).is_some())
            .filter_map(|item| Some((item, item.outside()?)))
            .collect();
        for (index, (one, first)) in outside.iter().enumerate() {
            if let Some([across, down]) = shape.panel(&one.panel) {
                let [w, h] = first.size;
                if one.at[0] - w / 2 < 0
                    || one.at[1] - h / 2 < 0
                    || one.at[0] + w / 2 > across
                    || one.at[1] + h / 2 > down
                {
                    check.faults.push(format!(
                        "{}'s {}, {} across, is over the edge of the {}",
                        one.what,
                        first.what,
                        said(w.max(h)),
                        one.panel
                    ));
                }
            }
            for (other, second) in &outside[index + 1..] {
                if one.panel != other.panel {
                    continue;
                }
                let (dx, dy) = (
                    i64::from(one.at[0] - other.at[0]),
                    i64::from(one.at[1] - other.at[1]),
                );
                let meets = if first.round && second.round {
                    let reach = i64::from(first.size[0] + second.size[0]) / 2;
                    dx * dx + dy * dy < reach * reach
                } else {
                    dx.abs() < i64::from(first.size[0] + second.size[0]) / 2
                        && dy.abs() < i64::from(first.size[1] + second.size[1]) / 2
                };
                if meets {
                    check.faults.push(format!(
                        "{}'s {} and {}'s {} are in each other's way outside the {}: they are \
                         {} and {} across",
                        one.what,
                        first.what,
                        other.what,
                        second.what,
                        one.panel,
                        said(first.size[0].max(first.size[1])),
                        said(second.size[0].max(second.size[1]))
                    ));
                }
            }
        }
        // What a maker's sheet does not state is not checked, and said.
        for kind in &ITEM_KINDS {
            let used = self
                .items
                .iter()
                .any(|item| item.kind == kind.name && item.as_its_kind());
            if let (true, Some(sheet), false) = (used, kind.sheet, kind.lacks.is_empty()) {
                check.notes.push(format!(
                    "{} is taken to be {} {}, whose sheet does not state {}: that is not checked",
                    kind.about, sheet.whose, sheet.part, kind.lacks
                ));
            }
        }
        // What is to be known of each knob's fit, once for each kind of
        // fit.
        let mut fits: Vec<String> = Vec::new();
        for item in &self.items {
            if let (Some(knob), Some(shaft)) = (item.fitted(), item.shaft_of())
                && let Ok(Some(note)) = knob.fits(shaft)
            {
                let note = format!("the `{}` knob: {note}", knob.name);
                if !fits.contains(&note) {
                    fits.push(note);
                }
            }
        }
        check.notes.extend(fits);
        // A name that has no clear place beside its thing, and a word
        // that would be printed over a hole.
        for label in self.labels(false) {
            if !label.clear {
                check.faults.push(format!(
                    "the name of {} has no clear place beside it on the {}: every side is under \
                     another thing or over the edge; move it or its neighbour",
                    label.what, label.panel
                ));
            }
        }
        for legend in &self.legends {
            let height = legend.height.unwrap_or(3_000);
            let wide = i32::try_from(legend.text.chars().count()).unwrap_or(40) * height * 6 / 10;
            let about = [
                legend.at[0] - wide / 2,
                legend.at[1] - height,
                legend.at[0] + wide / 2,
                legend.at[1],
            ];
            for item in &self.items {
                if item.panel != legend.panel {
                    continue;
                }
                let covered = item.openings().iter().any(|opening| {
                    let [w, h] = opening.cut.unwrap_or([opening.drill; 2]);
                    overlap(
                        about,
                        [
                            opening.at[0] - w / 2,
                            opening.at[1] - h / 2,
                            opening.at[0] + w / 2,
                            opening.at[1] + h / 2,
                        ],
                    )
                });
                if covered {
                    check.faults.push(format!(
                        "the word \"{}\" on the {} is over the hole of {}: it would be printed \
                         where the panel is cut",
                        legend.text, legend.panel, item.what
                    ));
                }
            }
        }

        // The board: inside the walls, its parts above the floor, and
        // clear of what does not sit on it.
        match (board.and_then(Board::extent), &self.board) {
            (Some([left, top, right, bottom]), Some(place)) => {
                let board = board.expect("it has an extent");
                let (wide, long) = (right - left, bottom - top);
                // What is soldered to the board comes through the top
                // where the board has it, and nowhere else.
                for (what, at, _) in board.through_face(place.at) {
                    let Some(item) = self
                        .items
                        .iter()
                        .find(|item| item.what == what && item.panel == "top")
                    else {
                        continue;
                    };
                    let off = f64::from(item.at[0] - at[0]).hypot(f64::from(item.at[1] - at[1]));
                    if off.round() as i32 > OVER_ITS_PART {
                        check.faults.push(format!(
                            "the hole for {what} is {} from the left and {} from the back of \
                             the top, and {what} on the board comes through {} from the left \
                             and {} from the back, {} away: move the part on the board, or \
                             `refit` puts the hole over it",
                            said(item.at[0]),
                            said(item.at[1]),
                            said(at[0]),
                            said(at[1]),
                            said(off.round() as i32)
                        ));
                    }
                }
                let faults_before = check.faults.len();
                let solid: Solid = [
                    [place.at[0], place.at[0] + wide],
                    [place.at[1], place.at[1] + long],
                    [
                        face + place.under,
                        face + place.under + BOARD_THICK + place.tall,
                    ],
                ];
                let inside = wall + CLEARANCE;
                // A cast box is narrower at its floor than at its rim:
                // the board is held to the inside where its top is.
                let fits = match record {
                    Some(record) => {
                        let [long_in, wide_in] = record.inside_at(solid[2][0] - record.floor);
                        solid[0][0] >= (x - wide_in) / 2 + CLEARANCE
                            && solid[0][1] <= (x + wide_in) / 2 - CLEARANCE
                            && solid[1][0] >= (y - long_in) / 2 + CLEARANCE
                            && solid[1][1] <= (y + long_in) / 2 - CLEARANCE
                    }
                    None => {
                        solid[0][0] >= inside
                            && solid[0][1] <= x - inside
                            && solid[1][0] >= inside
                            && solid[1][1] <= y - inside
                    }
                };
                // Small enough for the room and only in the wrong place:
                // said as that, with where it would fit.
                let room = match record {
                    Some(record) => {
                        let [long_in, wide_in] = record.inside_at(solid[2][0] - record.floor);
                        [
                            (x - wide_in) / 2 + CLEARANCE,
                            (x + wide_in) / 2 - CLEARANCE,
                            (y - long_in) / 2 + CLEARANCE,
                            (y + long_in) / 2 - CLEARANCE,
                        ]
                    }
                    None => [inside, x - inside, inside, y - inside],
                };
                let misplaced = !fits && wide <= room[1] - room[0] && long <= room[3] - room[2];
                if misplaced {
                    let near = [
                        ("left", room[0] - solid[0][0]),
                        ("right", solid[0][1] - room[1]),
                        ("back", room[2] - solid[1][0]),
                        ("front", solid[1][1] - room[3]),
                    ];
                    let walls: Vec<String> = near
                        .iter()
                        .filter(|(_, over)| *over > 0)
                        .map(|(wall, over)| format!("{} too near the {wall} wall", said(*over)))
                        .collect();
                    let to = [
                        place.at[0].clamp(room[0], room[1] - wide),
                        place.at[1].clamp(room[2], room[3] - long),
                    ];
                    check.faults.push(format!(
                        "the board, {} by {}, fits the box but not where it is put, {} from the \
                         left and {} from the back: it is {}, with {} to spare. It fits at {} and \
                         {}; `refit` puts it and what place all placed where they go in this box",
                        said(wide),
                        said(long),
                        said(place.at[0]),
                        said(place.at[1]),
                        walls.join(" and "),
                        said(CLEARANCE),
                        said(to[0]),
                        said(to[1])
                    ));
                }
                if !fits && !misplaced {
                    check.faults.push(match record {
                        Some(record) => {
                            let [long_in, wide_in] = record.inside_at(solid[2][0] - record.floor);
                            format!(
                                "the board, {} by {}, does not fit inside the walls with {} to \
                                 spare: where it sits the box is {} by {} inside, narrower than \
                                 at its rim",
                                said(wide),
                                said(long),
                                said(CLEARANCE),
                                said(wide_in),
                                said(long_in)
                            )
                        }
                        None => format!(
                            "the board, {} by {}, does not fit inside the walls with {} to spare",
                            said(wide),
                            said(long),
                            said(CLEARANCE)
                        ),
                    });
                }
                if bosses.iter().any(|boss| meet(boss, &solid)) {
                    check.faults.push(
                        "the board meets a corner boss of the lid's screws: cut its corner away \
                         or move it"
                            .to_owned(),
                    );
                }
                // As far as the rim of a cast box, where its lid sits.
                let floor = match record {
                    Some(record) => record.floor + record.inside_height,
                    None if shape.panels().contains(&"bottom") => z - wall,
                    None => z,
                };
                if solid[2][1] > floor {
                    check.faults.push(format!(
                        "the board's parts reach {} under the top, and the box is {} deep inside",
                        said(solid[2][1] - face),
                        said(floor - face)
                    ));
                }
                // What is soldered to the board is not in its way.
                let on_board = |what: &str| {
                    board.parts.iter().any(|placed| {
                        matches!(placed.key(), Some(Key::Part(name)) if name == what)
                            && board
                                .footprint(&placed.footprint)
                                .is_some_and(|footprint| footprint.panel.is_some())
                    })
                };
                for (item, body) in &solids {
                    if item.behind() > 0 && !on_board(&item.what) && meet(body, &solid) {
                        check.faults.push(format!(
                            "{} on the {} is in the board's way",
                            item.what, item.panel
                        ));
                    }
                }
                // Said when it fits, too: with how near a wall it comes.
                if check.faults.len() == faults_before {
                    let spare = [
                        ("left", solid[0][0] - room[0]),
                        ("right", room[1] - solid[0][1]),
                        ("back", solid[1][0] - room[2]),
                        ("front", room[3] - solid[1][1]),
                    ];
                    let (nearest, least) = spare
                        .iter()
                        .min_by_key(|(_, spare)| *spare)
                        .expect("four walls");
                    check.notes.push(format!(
                        "the board, {} by {}, fits where it sits, {} from the left and {} from \
                         the back, {} under the top with its parts taken to stand {} from it: \
                         it is clear of what is on the panels, and {} from the {nearest} \
                         wall, the nearest, of which {} is to be kept{}",
                        said(wide),
                        said(long),
                        said(place.at[0]),
                        said(place.at[1]),
                        said(place.under),
                        said(place.tall),
                        said(*least + CLEARANCE),
                        said(CLEARANCE),
                        above_said(
                            &above(
                                solids
                                    .iter()
                                    .filter(|(item, _)| item.behind() > 0 && !on_board(&item.what))
                                    .map(|(item, body)| (item.what.as_str(), *body)),
                                [solid[0], solid[1]],
                                solid[2][0],
                                face,
                            ),
                            place.under
                        )
                    ));
                }
            }
            (Some([left, top, right, bottom]), None) => {
                let (wide, long) = (right - left, bottom - top);
                check.left.push(match self.board_room(board) {
                    Some(room) => format!(
                        "where the board sits in the box is not said, so its fit is not \
                         checked. The largest room under the top that nothing on a panel \
                         reaches into is {} by {}, {} from the left and {} from the back (for a \
                         board {} under the top whose parts stand {} from it, which are ours); \
                         the board, {} by {}, {}{}",
                        said(room.size[0]),
                        said(room.size[1]),
                        said(room.at[0]),
                        said(room.at[1]),
                        said(room.under),
                        said(room.tall),
                        said(wide),
                        said(long),
                        if wide <= room.size[0] && long <= room.size[1] {
                            format!(
                                "fits in it: `board` with `at` {}, {} puts it there",
                                said(room.at[0]).trim_end_matches(" mm"),
                                said(room.at[1]).trim_end_matches(" mm")
                            )
                        } else {
                            "is larger than it".to_owned()
                        },
                        above_said(&room.above, room.under)
                    ),
                    None => "where the board sits in the box is not said, so its fit is not \
                             checked; nothing on a panel leaves a board room under the top"
                        .to_owned(),
                });
            }
            _ => {}
        }
        if let (Some(board), Shape::Box { name }) = (board, shape)
            && let Some(its) = &board.enclosure
            && !its.eq_ignore_ascii_case(name)
        {
            check.left.push(format!(
                "the board is laid out for a {its}, and the box is a {name}"
            ));
        }

        // The material: weight, cost, and whether it screens.
        let has = |kind: &str| self.items.iter().any(|item| item.kind == kind);
        match self.material_of(catalogue) {
            None => check.left.push(match &self.material {
                Some(id) => format!("the catalogue has no material `{id}`"),
                None => "the box is of no material yet".to_owned(),
            }),
            Some(material) => {
                let conducts = material
                    .params
                    .get("conducts")
                    .map(|text| text.eq_ignore_ascii_case("yes"));
                // Its panels' area less its holes, times its wall, in
                // cubic millimetres; grams by the density in kg/m³.
                let mut area: i64 = shape
                    .panels()
                    .iter()
                    .filter_map(|name| shape.panel(name))
                    .map(|[w, h]| i64::from(w) * i64::from(h))
                    .sum();
                for opening in self.openings() {
                    area -= match opening.cut {
                        Some([w, h]) => i64::from(w) * i64::from(h),
                        None => {
                            (std::f64::consts::FRAC_PI_4 * f64::from(opening.drill).powi(2)) as i64
                        }
                    };
                }
                let cubic_mm = area as f64 / 1e6 * f64::from(wall) / 1e3;
                match material.number("density") {
                    Some(density) => {
                        let grams = (cubic_mm * density / 1e6).round() as i64;
                        check.weight = Some(grams);
                        let per_kg = material
                            .params
                            .get("cost_per_kg")
                            .and_then(|text| money(text));
                        match (per_kg, material.params.get("cost_currency")) {
                            (Some(per_kg), Some(currency)) => {
                                // To the hundredth: the weight is not
                                // known more nearly than that.
                                let amount = (per_kg * grams + 500) / 1000;
                                check.cost = Some(format!(
                                    "{} {currency}",
                                    money_text((amount + 50) / 100 * 100)
                                ));
                            }
                            _ if matches!(shape, Shape::Box { .. }) => {}
                            _ => check.notes.push(format!(
                                "{}'s record states no `cost_per_kg` with its `cost_currency`: \
                                 what the material costs is not said",
                                material.id
                            )),
                        }
                    }
                    None => check.notes.push(format!(
                        "{}'s record states no `density`: the box's weight is not said",
                        material.id
                    )),
                }
                check.screens = conducts;
                let hears = circuit.ports.iter().any(|port| port.kind == "input");
                match conducts {
                    Some(false) if hears => check.faults.push(format!(
                        "{} does not conduct, so the box screens nothing and the input will pick \
                         up hum: line it with foil or conductive paint joined to the circuit's \
                         ground, or choose a metal",
                        material.id
                    )),
                    Some(true) => {
                        let insulated = self
                            .finish
                            .as_deref()
                            .is_some_and(|finish| finish != "bare");
                        if mains && !has("bond") {
                            check.left.push(
                                "a metal box fed from the mains has a protective earth: place an \
                                 earth stud (`bond`) beside the inlet"
                                    .to_owned(),
                            );
                        } else if !mains && !has("bond") && !has("jack") {
                            check.left.push(
                                "nothing joins the metal box to the circuit's ground: a jack with \
                                 a metal bush, or an earth stud (`bond`)"
                                    .to_owned(),
                            );
                        }
                        if insulated {
                            check.notes.push(format!(
                                "the {} finish does not conduct: clear it from under whatever \
                                 joins the box to ground",
                                self.finish.as_deref().unwrap_or_default()
                            ));
                        }
                    }
                    Some(false) => {}
                    None => check.notes.push(format!(
                        "{}'s record does not say whether it `conducts`: screening is not checked",
                        material.id
                    )),
                }
                if mains && conducts == Some(false) {
                    check.notes.push(
                        "a box that does not conduct gives no protective earth: every metal part \
                         that can be touched (a chassis, shafts, jacks) is earthed by wire, or the \
                         build is double insulated"
                            .to_owned(),
                    );
                }
            }
        }
        if mains {
            for (kind, text) in [
                (
                    "mains",
                    "it is fed from the mains and has no mains inlet (`mains`)",
                ),
                (
                    "fuse",
                    "it is fed from the mains and has no fuse holder (`fuse`)",
                ),
            ] {
                if !has(kind) {
                    check.left.push(text.to_owned());
                }
            }
            check.notes.push(
                "mains: creepage and clearance of the wiring, the fuse's rating and the earth's \
                 continuity are not checked here; they are checked on the build"
                    .to_owned(),
            );
        }
        self.art_check(&mut check.faults, &mut check.notes);
        check
    }

    /// The box and the hardware on its panels, as lines for the bill of
    /// materials: what is in no schematic.
    pub fn hardware(&self) -> Vec<Extra> {
        let Some(shape) = &self.shape else {
            return Vec::new();
        };
        let line = |id: &str, description: String, quantity: usize| Extra {
            id: id.to_owned(),
            description,
            quantity: u32::try_from(quantity).unwrap_or(u32::MAX),
            note: String::new(),
            price: None,
        };
        let material = self.material.as_deref().unwrap_or("no material yet");
        let mut lines = vec![line(
            "enclosure",
            match shape {
                Shape::Box { name } => match shape.record() {
                    // The maker's number is the natural finish's: another
                    // finish has its own, which `enclosure boxes` lists.
                    Some(record) => format!(
                        "{name} die-cast enclosure ({material}): {} {}, with its lid and {} screws",
                        record.maker, record.parts[0].0, record.screws
                    ),
                    None => format!("{name} die-cast enclosure ({material})"),
                },
                other => format!("{}, of {material}", other.said()),
            },
            1,
        )];
        if let Some(record) = shape.record() {
            lines.push(Extra {
                note: "they come with the box".to_owned(),
                ..line(
                    "lid-screw",
                    format!("{} for the lid, thread {}", record.screw, record.thread),
                    record.screws,
                )
            });
        }
        // Each as the part its kind is checked as, where every one of
        // them is that part; a part with sizes of its own is only named.
        for (id, kind, what) in [
            ("knob", "control", "knob for a 6 mm shaft"),
            ("jack-socket", "jack", "6.35 mm jack socket for a panel"),
            ("supply-socket", "socket", "supply socket for a panel"),
            ("footswitch", "footswitch", "footswitch"),
            ("lamp-bezel", "lamp", "bezel for a 5 mm LED"),
            (
                "tube-socket-noval",
                "tube_noval",
                "nine-pin tube socket for a chassis",
            ),
            (
                "tube-socket-octal",
                "tube_octal",
                "octal tube socket for a chassis",
            ),
            ("mains-inlet", "mains", "mains inlet, IEC C14"),
            ("fuse-holder", "fuse", "panel fuse holder with its fuse"),
            (
                "earth-stud",
                "bond",
                "M4 earth stud with a toothed washer and a tag",
            ),
            ("foot", "foot", "foot that sticks on"),
        ] {
            let of: Vec<&Item> = self
                .items
                .iter()
                .filter(|item| item.kind == kind && item.fitted().is_none())
                .collect();
            if kind == "control" {
                // A knob that is chosen is a line of its own.
                for knob in &hardware::KNOBS {
                    let count = self
                        .items
                        .iter()
                        .filter(|item| item.fitted() == Some(knob))
                        .count();
                    if count > 0 {
                        lines.push(line(&format!("knob-{}", knob.name), knob.line(), count));
                    }
                }
            }
            if of.is_empty() {
                continue;
            }
            // The knob is ours: the potentiometer is the circuit's.
            let sheet = item_kind_named(kind)
                .and_then(|known| known.sheet)
                .filter(|_| kind != "control" && of.iter().all(|item| item.as_its_kind()));
            lines.push(line(
                id,
                match sheet {
                    Some(sheet) => format!(
                        "{what}: checked as {} {}",
                        sheet.whose,
                        sheet.part.split(',').next().unwrap_or(sheet.part)
                    ),
                    None => what.to_owned(),
                },
                of.len(),
            ));
        }
        let screwed = self
            .items
            .iter()
            .filter(|item| item.ears().is_some())
            .count();
        if screwed > 0 {
            lines.push(line(
                "socket-screw",
                "M3 screw with its nut and a washer, for a tube socket's or an inlet's two holes"
                    .to_owned(),
                2 * screwed,
            ));
        }
        let bolted = self
            .items
            .iter()
            .filter(|item| item.kind == "transformer")
            .count();
        if bolted > 0 {
            lines.push(line(
                "transformer-bolt",
                "bolt with its nut and a toothed washer, for a transformer's mounting holes"
                    .to_owned(),
                4 * bolted,
            ));
        }
        lines
    }

    /// As a command and a tool say it.
    pub fn text(&self, check: &Check) -> String {
        let mut text = String::new();
        match &self.shape {
            Some(shape) => {
                let _ = writeln!(text, "{}", shape.said());
            }
            None => text.push_str("no box yet\n"),
        }
        let _ = writeln!(
            text,
            "material: {}{}",
            self.material.as_deref().unwrap_or("none yet"),
            self.finish
                .as_ref()
                .map_or_else(String::new, |finish| format!(", {finish}"))
        );
        if self.artwork.colour.is_some() || self.gloss.is_some() {
            let _ = writeln!(
                text,
                "look: {}",
                [&self.artwork.colour, &self.gloss]
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if let Some(grams) = check.weight {
            let _ = writeln!(
                text,
                "weight: about {} g of material{}",
                grams,
                check
                    .cost
                    .as_ref()
                    .map_or_else(String::new, |cost| format!(", {cost}"))
            );
        }
        if let Some(screens) = check.screens {
            let _ = writeln!(
                text,
                "screening: {}",
                if screens {
                    "the box conducts, and screens what is in it"
                } else {
                    "the box does not conduct, and screens nothing"
                }
            );
        }
        if check.mains {
            text.push_str("fed from the mains\n");
        }
        for panel in PANELS {
            let on: Vec<&Item> = self
                .items
                .iter()
                .filter(|item| item.panel == panel)
                .collect();
            if on.is_empty() {
                continue;
            }
            let _ = writeln!(text, "{panel}:");
            for item in on {
                let hole = match (item.kind.as_str(), item.cut()) {
                    ("vent", _) => {
                        format!("{} holes of {}", item.openings().len(), said(item.drill()))
                    }
                    ("transformer", _) => {
                        let [w, h] = item.size.unwrap_or([0, 0]);
                        format!(
                            "4 holes of {} on centres of {} by {}",
                            said(item.drill()),
                            said(w),
                            said(h)
                        )
                    }
                    (_, Some([w, h])) => format!("a cut-out of {} by {}", said(w), said(h)),
                    ("foot", _) => "no hole".to_owned(),
                    _ => format!("a hole of {}", said(item.drill())),
                };
                let _ = writeln!(
                    text,
                    "  {} ({}): {hole}, {} from the left, {} from the top{}",
                    item.what,
                    item.kind,
                    said(item.at[0]),
                    said(item.at[1]),
                    [
                        item.knob.as_ref().map(|knob| format!("the `{knob}` knob")),
                        item.shaft.as_ref().map(|shaft| format!("a {shaft} shaft")),
                        item.finish.as_ref().map(Finish::said),
                    ]
                    .into_iter()
                    .flatten()
                    .fold(String::new(), |all, one| all + "; " + &one)
                );
            }
        }
        for legend in &self.legends {
            let _ = writeln!(text, "legend on the {}: {}", legend.panel, legend.text);
        }
        if !self.artwork.marks.is_empty() {
            let _ = writeln!(
                text,
                "artwork: {} marks on the {}",
                self.artwork.marks.len(),
                self.art_panels().join(", ")
            );
        }
        if !self.variants.is_empty() {
            let _ = writeln!(
                text,
                "artwork kept: {}",
                self.variants.keys().cloned().collect::<Vec<_>>().join(", ")
            );
        }
        if !self.candidates.is_empty() {
            let _ = writeln!(
                text,
                "candidates for its artwork: {} (`daudio enclosure art candidates`)",
                self.candidates
                    .iter()
                    .map(|known| if self.is_chosen(known) {
                        format!("{} (chosen)", known.id)
                    } else {
                        known.id.clone()
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        for (title, lines) in [
            ("left to do", &check.left),
            ("wrong", &check.faults),
            ("to know", &check.notes),
        ] {
            if !lines.is_empty() {
                let _ = writeln!(text, "{title}:");
                for line in lines {
                    let _ = writeln!(text, "  {line}");
                }
            }
        }
        if check.left.is_empty() && check.faults.is_empty() && self.shape.is_some() {
            text.push_str("nothing is left to do, and nothing is wrong\n");
        }
        text
    }
}
