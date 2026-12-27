//! What is fitted to what comes through a panel: the knob on a
//! control's shaft, and the shapes of the nuts, levers and lenses the
//! solid shows.
//!
//! A shape here is ours: a few rings stacked, made from a handful of
//! figures. Where a knob is a maker's part its width, its height and one
//! more figure are the maker's catalogue's, named with the page and the
//! day; everything else about its shape is ours and looks only. No
//! maker's drawing or model is here.

use super::{Source, said};
use std::fmt::Write as _;

/// The day the sheets here were read.
const DAY: &str = "2026-12-27";

/// A shaft a control can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shaft {
    pub name: &'static str,
    pub about: &'static str,
    /// Its diameter.
    pub across: i32,
    /// Across its flat, where it has one.
    pub flat: Option<i32>,
    pub knurled: bool,
}

/// Taiwan Alpha's sheet of the RV16AF series, its page "Metal Shaft
/// Type": K (knurled) and F (flatted, 4.5 mm across the flat) and R
/// (round) of 6 mm, and R1, round of 6.35 mm.
pub const SHAFT_SHEET: Source = Source {
    whose: "Taiwan Alpha",
    part: "RV16AF, the 16 mm metal shaft series: Metal Shaft Type, page 6",
    page: "https://www.taiwanalpha.com/downloads?id=94&target=products",
    day: DAY,
};

pub const SHAFTS: [Shaft; 4] = [
    Shaft {
        name: "round-6",
        about: "the sheet's R type: round, 6 mm",
        across: 6_000,
        flat: None,
        knurled: false,
    },
    Shaft {
        name: "flat-6",
        about: "the sheet's F type: 6 mm with a flat, 4.5 mm across it",
        across: 6_000,
        flat: Some(4_500),
        knurled: false,
    },
    Shaft {
        name: "knurled-6",
        about: "the sheet's K type: 6 mm, knurled and slotted",
        across: 6_000,
        flat: None,
        knurled: true,
    },
    Shaft {
        name: "round-6.35",
        about: "the sheet's R1 type: round, 6.35 mm",
        across: 6_350,
        flat: None,
        knurled: false,
    },
];

/// The shaft a control is taken to have while none is said. Ours: the
/// sheet offers four and names none as the usual.
pub const USUAL_SHAFT: &str = "round-6";

/// How much wider than its shaft a knob's hole may be and still be held
/// true by its set screw. Ours.
pub const PLAY: i32 = 400;

/// How far above its panel a knob's underside is, over the nut. Ours.
pub const LIFT: i32 = 3_000;

pub fn shaft(name: &str) -> Option<&'static Shaft> {
    SHAFTS.iter().find(|shaft| shaft.name == name)
}

/// How a knob is shaped, and what its third figure is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Round, narrowing upwards: `third` is its width at the top.
    Round,
    /// A round body with a nose: `third` is from its back to the middle
    /// of its shaft.
    Pointer,
    /// A bar that narrows to a ridge: `third` is from its back to the
    /// middle of its shaft.
    Bar,
    /// A round body on a wider skirt: `third` is the body's width.
    Skirted,
}

impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Self::Round => "round",
            Self::Pointer => "pointer",
            Self::Bar => "bar",
            Self::Skirted => "skirted",
        }
    }
}

/// A knob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Knob {
    pub name: &'static str,
    pub about: &'static str,
    pub form: Form,
    /// The widest it is, its nose with it.
    pub across: i32,
    /// From its underside to its top.
    pub tall: i32,
    /// What [`Form`] says of it.
    pub third: i32,
    /// The hole for the shaft.
    pub hole: i32,
    /// What it is made of, one of [`super::MADE_OF`].
    pub made_of: &'static str,
    /// The maker's document, where it is a maker's part.
    pub sheet: Option<Source>,
    /// Which figure is the sheet's, which is read off its drawing and
    /// which is ours.
    pub said: &'static str,
    /// What the sheet does not state.
    pub lacks: &'static str,
}

/// A length in sixty-fourths of an inch, as the catalogue writes its
/// fractions, to the nearest micrometre.
const fn in64(parts: i32) -> i32 {
    (parts * 25_400 + 32) / 64
}

/// Davies Molding's catalogue 56, read in the copy a distributor keeps:
/// the maker's own site refuses to be read by a program.
const fn davies(part: &'static str) -> Option<Source> {
    Some(Source {
        whose: "Davies Molding, catalog 56",
        part,
        page: "https://media.onlinecomponents.com/productfiles/mf-dav/daviesmoldinglrcatalog.pdf",
        day: DAY,
    })
}

const DAVIES_LACKS: &str = "the depth of its hole, its colours and its weight; the catalogue \
                            lists it with and without a set screw";

const fn ours(
    name: &'static str,
    about: &'static str,
    form: Form,
    [across, tall, third]: [i32; 3],
    made_of: &'static str,
) -> Knob {
    Knob {
        name,
        about,
        form,
        across,
        tall,
        third,
        hole: 6_000,
        made_of,
        sheet: None,
        said: "ours, every figure of it: a shape to look at, of no maker's part",
        lacks: "",
    }
}

pub const KNOBS: [Knob; 8] = [
    ours(
        "plain",
        "a plain round knob, as a control is drawn while none is chosen",
        Form::Round,
        [15_000, 15_000, 15_000],
        "plastic",
    ),
    Knob {
        name: "davies-1900",
        about: "Davies 1900, a small round instrument knob",
        form: Form::Round,
        across: in64(32),
        tall: in64(40),
        third: in64(30),
        hole: in64(16),
        made_of: "plastic",
        sheet: davies("1900, Instrument, page 26: A 1/2, B 5/8, C 15/32 in"),
        said: "the catalogue's: A, its width at the foot; B, its height; C, its width at the \
               top; the 1/4 in plain moulded hole. Ours: the rest of its shape",
        lacks: DAVIES_LACKS,
    },
    Knob {
        name: "davies-1510",
        about: "Davies 1510, a short pointer bar",
        form: Form::Bar,
        across: in64(48),
        tall: in64(36),
        third: in64(26),
        hole: in64(16),
        made_of: "plastic",
        sheet: davies("1510, Pointer, page 27: A 3/4, B 9/16, C 13/32 in"),
        said: "the catalogue's: A, its length; B, its height; the 1/4 in plain moulded hole. \
               Read off its drawing, which has no words: C, from its back to the middle of the \
               shaft. Ours: the rest of its shape",
        lacks: DAVIES_LACKS,
    },
    Knob {
        name: "davies-1400",
        about: "Davies 1400, a small round knob with a pointer",
        form: Form::Pointer,
        across: in64(54),
        tall: in64(26),
        third: in64(22),
        hole: in64(16),
        made_of: "plastic",
        sheet: davies("1400, Pointer, page 27: A 27/32, B 13/32, C 11/32 in"),
        said: "the catalogue's: A, its length with its pointer; B, its height; the 1/4 in plain \
               moulded hole. Read off its drawing, which has no words: C, from its back to the \
               middle of the shaft. Ours: the rest of its shape",
        lacks: DAVIES_LACKS,
    },
    Knob {
        name: "davies-1470",
        about: "Davies 1470, a large round knob with a pointer",
        form: Form::Pointer,
        across: in64(72),
        tall: in64(32),
        third: in64(28),
        hole: in64(16),
        made_of: "plastic",
        sheet: davies("1470, Pointer, page 27: A 1 1/8, B 1/2, C 7/16 in"),
        said: "the catalogue's: A, its length with its pointer; B, its height; the 1/4 in plain \
               moulded hole. Read off its drawing, which has no words: C, from its back to the \
               middle of the shaft. Ours: the rest of its shape",
        lacks: DAVIES_LACKS,
    },
    Knob {
        name: "davies-1910",
        about: "Davies 1910, a small skirted knob",
        form: Form::Skirted,
        across: in64(48),
        tall: in64(32),
        third: in64(34),
        hole: in64(16),
        made_of: "plastic",
        sheet: davies("1910, Skirted, page 29: A 3/4, B 1/2, C 17/32 in"),
        said: "the catalogue's: A, its skirt's width; B, its height; C, its body's width; the \
               1/4 in plain moulded hole. Ours: the rest of its shape",
        lacks: DAVIES_LACKS,
    },
    ours(
        "chicken-head",
        "a chicken head: a tall bar that ends in a point",
        Form::Bar,
        [23_000, 14_000, 9_000],
        "plastic",
    ),
    ours(
        "aluminium",
        "a turned aluminium knob",
        Form::Round,
        [14_000, 14_000, 13_000],
        "metal",
    ),
];

pub fn knob(name: &str) -> Option<&'static Knob> {
    KNOBS.iter().find(|knob| knob.name == name)
}

/// How many corners a ring of a knob has.
const SIDES: usize = 32;

/// One piece of what is seen of a thing: rings on its panel, each an
/// outline and how far out it is, of the same number of corners.
pub type Rings = Vec<(Vec<[i32; 2]>, i32)>;

/// A circle about a place, as corners; the first is straight up the
/// panel.
pub fn circle(at: [i32; 2], across: i32, sides: usize) -> Vec<[i32; 2]> {
    let radius = f64::from(across) / 2.0;
    (0..sides)
        .map(|step| {
            let angle = std::f64::consts::TAU * step as f64 / sides as f64;
            [
                at[0] + (radius * angle.sin()).round() as i32,
                at[1] - (radius * angle.cos()).round() as i32,
            ]
        })
        .collect()
}

/// An outline drawn about a place made narrower and shorter about it,
/// in thousandths.
fn scaled(outline: &[[i32; 2]], at: [i32; 2], [across, along]: [i32; 2]) -> Vec<[i32; 2]> {
    let part = |length: i32, of: i32| (i64::from(length) * i64::from(of) / 1000) as i32;
    outline
        .iter()
        .map(|[u, v]| {
            [
                at[0] + part(u - at[0], across),
                at[1] + part(v - at[1], along),
            ]
        })
        .collect()
}

impl Knob {
    /// Whether it goes on a shaft, with what is to be known of the fit;
    /// or why it does not. The rule is ours: a set screw holds a knob on
    /// a round or a flatted shaft that its hole is no narrower than and
    /// no more than [`PLAY`] wider than, and on no knurled one.
    pub fn fits(&self, shaft: &Shaft) -> Result<Option<String>, String> {
        if shaft.knurled {
            return Err(format!(
                "`{}` is held by a set screw, and a {} shaft is knurled and slotted: it takes \
                 a knob that is pushed on, of which there is none here",
                self.name, shaft.name
            ));
        }
        if self.hole < shaft.across {
            return Err(format!(
                "`{}` has a hole of {} and the {} shaft is {} across: it does not go on",
                self.name,
                said(self.hole),
                shaft.name,
                said(shaft.across)
            ));
        }
        let play = self.hole - shaft.across;
        if play > PLAY {
            return Err(format!(
                "`{}` has a hole of {} and the {} shaft is {} across: {} of play is more than \
                 a set screw holds true",
                self.name,
                said(self.hole),
                shaft.name,
                said(shaft.across),
                said(play)
            ));
        }
        Ok((play > 0).then(|| {
            format!(
                "its hole of {} is {} wider than the {} shaft: the set screw takes that up, \
                 and the knob sits that much off its middle",
                said(self.hole),
                said(play),
                shaft.name
            )
        }))
    }

    /// How far from the middle of its shaft it reaches as it is turned.
    pub fn reach(&self) -> i32 {
        match self.form {
            Form::Round | Form::Skirted => self.across / 2,
            Form::Pointer | Form::Bar => self.third.max(self.across - self.third),
        }
    }

    /// Its shape on a shaft at a place, pointing straight up its panel:
    /// where it points is not said by an enclosure.
    pub fn rings(&self, at: [i32; 2]) -> Rings {
        let (foot, top) = (LIFT, LIFT + self.tall);
        match self.form {
            Form::Round => vec![
                (circle(at, self.across, SIDES), foot),
                (circle(at, self.third, SIDES), top - 600),
                (circle(at, (self.third - 1_200).max(1_000), SIDES), top),
            ],
            Form::Skirted => {
                let body = self.third;
                vec![
                    (circle(at, self.across, SIDES), foot),
                    (circle(at, self.across, SIDES), foot + 700),
                    (circle(at, body, SIDES), foot + self.tall * 3 / 10),
                    (circle(at, body * 94 / 100, SIDES), top - 500),
                    (circle(at, (body * 94 / 100 - 1_000).max(1_000), SIDES), top),
                ]
            }
            Form::Pointer => {
                let (back, tip) = (f64::from(self.third), f64::from(self.across - self.third));
                // A circle of the back's radius, drawn out to the tip
                // over an eighth of a turn each side of it.
                let outline: Vec<[i32; 2]> = (0..SIDES)
                    .map(|step| {
                        let angle = std::f64::consts::TAU * step as f64 / SIDES as f64;
                        let off = angle.min(std::f64::consts::TAU - angle);
                        let near = (1.0 - off / std::f64::consts::FRAC_PI_4).max(0.0);
                        let radius = back + (tip - back).max(0.0) * near.powf(1.5);
                        [
                            at[0] + (radius * angle.sin()).round() as i32,
                            at[1] - (radius * angle.cos()).round() as i32,
                        ]
                    })
                    .collect();
                vec![
                    (outline.clone(), foot),
                    (outline.clone(), foot + self.tall * 45 / 100),
                    (scaled(&outline, at, [850, 850]), top),
                ]
            }
            Form::Bar => {
                let (back, tip) = (self.third, self.across - self.third);
                let wide = self.across / 4;
                let half: [[i32; 2]; 4] = [
                    [wide * 6 / 10, -tip + wide / 2],
                    [wide, 0],
                    [wide * 12 / 10, back - wide / 2],
                    [wide * 7 / 10, back],
                ];
                let mut outline = vec![[at[0], at[1] - tip]];
                outline.extend(half.iter().map(|[u, v]| [at[0] + u, at[1] + v]));
                outline.extend(half.iter().rev().map(|[u, v]| [at[0] - u, at[1] + v]));
                vec![
                    (outline.clone(), foot),
                    (outline.clone(), foot + self.tall * 35 / 100),
                    (scaled(&outline, at, [450, 1000]), top),
                ]
            }
        }
    }

    /// What to buy, as a line of a bill says it.
    pub fn line(&self) -> String {
        match &self.sheet {
            Some(sheet) => format!(
                "{} {} knob, {} across and {} tall, for a shaft of {}",
                sheet.whose.split(',').next().unwrap_or(sheet.whose),
                self.name.rsplit('-').next().unwrap_or(self.name),
                said(self.across),
                said(self.tall),
                said(self.hole)
            ),
            None => format!(
                "{} knob, {} across and {} tall, for a {} shaft",
                self.name,
                said(self.across),
                said(self.tall),
                said(self.hole)
            ),
        }
    }
}

/// The knobs and the shafts, as a command and a tool say them.
pub fn text() -> String {
    let mut text = String::from("knobs, for a control:\n");
    for knob in &KNOBS {
        let _ = writeln!(
            text,
            "  {}: {}; {}, {} across, {} tall, a hole of {}, {}",
            knob.name,
            knob.about,
            knob.form.name(),
            said(knob.across),
            said(knob.tall),
            said(knob.hole),
            knob.made_of
        );
        let _ = writeln!(text, "    {}", knob.said);
        if let Some(sheet) = &knob.sheet {
            let _ = writeln!(
                text,
                "    from {}: {} ({}, read {})",
                sheet.whose, sheet.part, sheet.page, sheet.day
            );
        }
        if !knob.lacks.is_empty() {
            let _ = writeln!(text, "    not stated: {}", knob.lacks);
        }
        let fits: Vec<&str> = SHAFTS
            .iter()
            .filter(|shaft| knob.fits(shaft).is_ok())
            .map(|shaft| shaft.name)
            .collect();
        let _ = writeln!(text, "    goes on: {}", fits.join(", "));
    }
    let _ = writeln!(
        text,
        "shafts, of a control ({} while none is said, which is ours):",
        USUAL_SHAFT
    );
    for shaft in &SHAFTS {
        let _ = writeln!(text, "  {}: {}", shaft.name, shaft.about);
    }
    let _ = writeln!(
        text,
        "  from {}: {} ({}, read {})",
        SHAFT_SHEET.whose, SHAFT_SHEET.part, SHAFT_SHEET.page, SHAFT_SHEET.day
    );
    let _ = writeln!(
        text,
        "ours: a knob is held by a set screw, on a round or a flatted shaft its hole is no \
         narrower than and at most {} wider than; its underside is {} above the panel; every \
         shape is ours, made from the figures above, and a pointer points straight up its panel",
        said(PLAY),
        said(LIFT)
    );
    text.push_str(
        "what else stands on a panel (a nut, a lever, a button, a bezel, a lens, a foot) is \
         drawn from its kind's own sizes, `daudio enclosure kinds`, and is ours where they say \
         nothing\n",
    );
    text
}
