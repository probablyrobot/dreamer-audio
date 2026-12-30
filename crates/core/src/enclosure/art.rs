//! Artwork: what is printed, etched or stuck on the panels of a box.
//!
//! It is part of `enclosure.json`: marks on panels, each with a name of
//! its own, and the colours of the box and of the ink. A mark is words,
//! a scale round a control, a line, a rectangle, a circle, or a graphic
//! read from an SVG file. Everything here is text made with no I/O: the
//! pieces the views show, the picture laid on the solid, and the files
//! written for whoever prints it are one drawing.
//!
//! A scale goes with its control's travel. A potentiometer's is 300
//! degrees, as its maker's sheet has it (Taiwan Alpha, the 16 mm metal
//! shaft series: "Total Rotational Angle 300±5°",
//! https://www.taiwanalpha.com/downloads?id=94&target=products, read
//! 2026-12-26).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::draw::Sheet;
use super::letters;
use super::paint::{self, Shape as Painted};
use super::{Enclosure, Item, Shape, said};
use crate::circuit::Circuit;

/// How far a potentiometer turns from one end to the other, in degrees.
pub const SWEEP: i32 = 300;
/// The knob a control is taken to wear, across: nobody's drawing, and
/// said as that wherever it matters. An item that says its `body` says
/// how wide it is behind the panel, not this.
pub const KNOB: i32 = 15_000;
/// How near the edge of its panel a mark may come.
pub const SAFE: i32 = 1_500;

/// How many places each way a picture that may be cut is counted at,
/// for how much of it is off its panel or under something.
const CUT_GRID: i64 = 64;
/// How far the box's colour is carried past the panel's edge in a file
/// for printing.
pub const BLEED: i32 = 2_000;
/// The smallest letters and the thinnest line a printer is taken to
/// hold. Each process and each printer has its own: ask before sending.
pub const LEAST_LETTERS: i32 = 1_200;
pub const LEAST_LINE: i32 = 150;
/// The ink where none is said.
pub const INK: &str = "#f2f2f2";

/// The artwork of a box.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artwork {
    /// The colour of the box under the artwork, as `#rrggbb`; its
    /// finish's usual colour where none is said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// The ink of a mark that says none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink: Option<String>,
    /// Colours by name, for whoever designs it: an operation that is
    /// given a name writes the colour it stands for.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub palette: BTreeMap<String, String>,
    /// What was asked for, kept with the design it is held to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<Brief>,
    /// The marks, the first of them lowest: a later one lies over an
    /// earlier.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
}

/// What somebody said they want the box to look like.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brief {
    /// Their own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mood: Option<String>,
    /// The family of colour that is to take most of the painted area:
    /// one of [`super::paint::FAMILIES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dominant: Option<String>,
}

impl Brief {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl Artwork {
    pub fn is_empty(&self) -> bool {
        self.brief.is_none()
            && self.colour.is_none()
            && self.ink.is_none()
            && self.palette.is_empty()
            && self.marks.is_empty()
    }

    /// A colour as it was given, or the one a name of the palette
    /// stands for; as `#rrggbb`. `none` stays `none`.
    pub fn hue(&self, given: &str) -> Result<String, String> {
        let given = given.to_ascii_lowercase();
        if given == "none" || is_colour(&given) {
            return Ok(given);
        }
        self.palette.get(&given).cloned().ok_or_else(|| {
            format!(
                "`{given}` is no colour: write `#rrggbb`, or a name of the palette{}",
                if self.palette.is_empty() {
                    ", which has none yet".to_owned()
                } else {
                    format!(
                        ": {}",
                        self.palette.keys().cloned().collect::<Vec<_>>().join(", ")
                    )
                }
            )
        })
    }
}

/// One mark on a panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    /// Its own name, by which it is moved, changed and removed.
    pub id: String,
    pub panel: String,
    /// Its ink, where it is not the artwork's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// Said of a picture that is meant to run off its panel or to lie
    /// partly under what is on it: it is cut at the panel's edge, and
    /// being over an edge or partly under a knob or a nut is not a
    /// fault of it. Only of a mark that [`Drawn::may_be_cut`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_be_cut: bool,
    pub mark: Drawn,
}

/// What a mark is. Lengths are micrometres on its panel, from the top
/// left corner as the panel is seen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Drawn {
    /// Words: `at` is the foot of the line, at its `align` (`left`,
    /// `middle` unless said, or `right`), and `turn` degrees clockwise.
    Text {
        at: [i32; 2],
        text: String,
        height: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn: Option<i32>,
        /// One of [`super::letters::FONTS`]; `sans` unless said.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        font: Option<String>,
    },
    /// Ticks round a control, from one end of its travel to the other,
    /// with what is written at each end.
    Scale {
        /// The control it is round.
        what: String,
        /// Where its ticks begin, from the control's middle.
        radius: i32,
        /// How many ticks, both ends counted.
        ticks: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
    Line {
        from: [i32; 2],
        to: [i32; 2],
        width: i32,
    },
    /// A rectangle by its middle and its size: an outline `width` wide,
    /// or filled.
    Rect {
        at: [i32; 2],
        size: [i32; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<i32>,
    },
    /// A circle: an outline `width` wide, or filled.
    Circle {
        at: [i32; 2],
        radius: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<i32>,
    },
    /// Shapes read from an SVG file, filled with the ink: its paths as
    /// they were written, the part of its own space they are in
    /// (`view`: left, top, width, height, in thousandths of its units),
    /// and where that goes on the panel, by its middle and its size.
    Graphic {
        at: [i32; 2],
        size: [i32; 2],
        view: [i32; 4],
        paths: Vec<String>,
        /// The file it was read from, as its name was given.
        source: String,
    },
    /// A pattern over the whole panel, in the mark's ink: one of
    /// [`PATTERNS`], its lines or dots `pitch` apart and `weight` wide,
    /// turned by `turn` degrees. `seed` makes the ones that are drawn by
    /// chance the same every time. With `clear` it keeps that far from
    /// everything on its panel and every other mark; without, it runs
    /// under them.
    Pattern {
        pattern: String,
        pitch: i32,
        weight: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seed: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clear: Option<i32>,
    },
    /// The whole panel going from the mark's ink to another colour,
    /// down the panel or `turn` degrees from that.
    Gradient {
        to: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn: Option<i32>,
    },
    /// A painting over the whole panel: free shapes, each with its own
    /// colours, in named parts ([`super::paint`]). `view` is the
    /// drawing's own sheet in thousandths of its units, and `window`
    /// the part of it this panel shows, all of it if not said; it is
    /// made as large as covers the panel, about its middle. `turn` is a
    /// quarter turn or two, for a side of a painting that wraps a box.
    Painting {
        view: [i32; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<[i32; 4]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn: Option<i32>,
        shapes: Vec<Painted>,
        /// The file it was read from, as its name was given.
        source: String,
    },
    /// A picture of pixels: over the whole panel, made as large as
    /// covers it, or with `at` and `size` its middle and how large.
    /// `file` is its name in the project's `art/`.
    Image {
        file: String,
        pixels: [u32; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<[i32; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<[i32; 2]>,
        source: String,
    },
}

/// A box unfolded about its top: the sheet's size, and each panel's
/// left, top, width and height on it with how it is turned there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unfolded {
    pub size: [i32; 2],
    pub panels: Vec<(String, [i32; 4], i32)>,
}

/// The least pixels to an inch a picture may come to at full size, and
/// what a print is taken to want. Ours, to ask a shop about.
pub const LEAST_PPI: f64 = 150.0;
pub const PRINT_PPI: f64 = 300.0;

/// Whether a picture's name in a project's `art/` is one: the first
/// sixteen digits of its hash and what it is.
pub fn is_picture_name(name: &str) -> bool {
    match name.split_once('.') {
        Some((hash, kind)) => {
            hash.len() == 16
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && matches!(kind, "png" | "jpg")
        }
        None => false,
    }
}

/// The patterns there are, each made here from lines and dots: none is
/// anybody's drawing.
pub const PATTERNS: [(&str, &str); 6] = [
    ("stripes", "straight lines"),
    (
        "waves",
        "lines that rise and fall; with a seed, each begins somewhere of its own",
    ),
    ("chevrons", "lines in a zigzag"),
    ("diamonds", "two sets of lines that cross"),
    (
        "dots",
        "dots in rows, each row half a step along from the last",
    ),
    (
        "noise",
        "dots scattered by chance: the same for the same seed",
    ),
];

/// How many lines or dots a pattern may be of.
pub const MOST: i64 = 20_000;

impl Drawn {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Scale { .. } => "scale",
            Self::Line { .. } => "line",
            Self::Rect { .. } => "rect",
            Self::Circle { .. } => "circle",
            Self::Graphic { .. } => "graphic",
            Self::Pattern { .. } => "pattern",
            Self::Gradient { .. } => "gradient",
            Self::Painting { .. } => "painting",
            Self::Image { .. } => "image",
        }
    }

    /// Whether it is a ground: something over the whole panel, which
    /// the rest lies on.
    pub fn is_ground(&self) -> bool {
        matches!(
            self,
            Self::Pattern { .. }
                | Self::Gradient { .. }
                | Self::Painting { .. }
                | Self::Image { .. }
        )
    }

    /// Whether it can be said to be a picture that may be cut: a
    /// graphic, or a rectangle or a circle that is filled. Letters, a
    /// scale and a line are to be read whole, and a ground is the whole
    /// of its panel already.
    pub fn may_be_cut(&self) -> bool {
        matches!(
            self,
            Self::Graphic { .. }
                | Self::Rect { width: None, .. }
                | Self::Circle { width: None, .. }
        )
    }

    /// Whether it lets nothing of what is under it through.
    pub fn covers(&self) -> bool {
        matches!(
            self,
            Self::Gradient { .. } | Self::Painting { .. } | Self::Image { at: None, .. }
        )
    }

    /// Whether a way of putting artwork on a box can make it. A
    /// gradient is printed in colour or not at all.
    pub fn suits(&self, process: Process) -> bool {
        !matches!(
            (self, process),
            (
                Self::Gradient { .. } | Self::Painting { .. } | Self::Image { .. },
                Process::Etch | Process::Screen
            )
        )
    }
}

/// How wide words are at a height: of `deco` as its strokes are, of the
/// computer's letters as they are likely to be.
pub fn text_wide(text: &str, height: i32, font: Option<&str>) -> i32 {
    if font == Some("deco") {
        letters::width(text, height)
    } else {
        i32::try_from(text.chars().count()).unwrap_or(60) * height * 6 / 10
    }
}

/// Numbers by chance that are the same for the same seed.
struct Chance(u32);

impl Chance {
    fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(2_654_435_761).max(1))
    }

    /// From nothing up to one.
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / f64::from(u32::MAX)
    }
}

/// A pattern over a panel of a size, as pieces of SVG in micrometres
/// made millimetres: the lines as one path to be stroked, or the dots as
/// one to be filled. And how many lines or dots that is.
fn pattern(
    name: &str,
    [w, h]: [i32; 2],
    pitch: i32,
    turn: i32,
    seed: Option<u32>,
    weight: i32,
) -> (String, bool, i64) {
    let (w, h, step) = (f64::from(w), f64::from(h), f64::from(pitch.max(1)));
    let centre = [w / 2.0, h / 2.0];
    let reach = w.hypot(h) / 2.0 + step;
    let rows = (reach / step).ceil() as i64;
    let mut chance = Chance::new(seed.unwrap_or(0));
    let mut data = String::new();
    let mut count = 0_i64;
    let mm = |value: f64| n(value.round() as i32);
    // A line along a direction, so far to its side, as points along it.
    let mut lines =
        |data: &mut String, degrees: f64, shape: &dyn Fn(f64, f64) -> f64, fine: f64| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            for row in -rows..=rows {
                let aside = row as f64 * step;
                let begun = if seed.is_some() { chance.next() } else { 0.0 };
                let mut along = -reach;
                let mut first = true;
                while along <= reach + fine {
                    let off = aside + shape(along, begun);
                    let (x, y) = (
                        centre[0] + along * cos - off * sin,
                        centre[1] + along * sin + off * cos,
                    );
                    data.push(if first { 'M' } else { 'L' });
                    data.push_str(&mm(x));
                    data.push(' ');
                    data.push_str(&mm(y));
                    first = false;
                    along += fine;
                }
                count += 1;
            }
        };
    let turn = f64::from(turn);
    match name {
        "waves" => lines(
            &mut data,
            turn,
            &|along, begun| {
                step * 0.3 * (std::f64::consts::TAU * (along / (step * 4.0) + begun)).sin()
            },
            step / 4.0,
        ),
        "chevrons" => lines(
            &mut data,
            turn,
            &|along, _| {
                let part = (along / (step * 2.0)).rem_euclid(1.0);
                step * 0.5 * (1.0 - 4.0 * (part - 0.5).abs())
            },
            step / 2.0,
        ),
        "diamonds" => {
            lines(&mut data, turn + 45.0, &|_, _| 0.0, 2.0 * reach);
            lines(&mut data, turn - 45.0, &|_, _| 0.0, 2.0 * reach);
        }
        "dots" | "noise" => {
            let (sin, cos) = turn.to_radians().sin_cos();
            let mut dot = |data: &mut String, x: f64, y: f64, r: f64| {
                if x < -r || y < -r || x > w + r || y > h + r {
                    return;
                }
                // A circle as two arcs.
                let _ = write!(
                    data,
                    "M{} {}a{r} {r} 0 1 0 {d} 0a{r} {r} 0 1 0 -{d} 0",
                    mm(x - r),
                    mm(y),
                    r = mm(r),
                    d = mm(2.0 * r)
                );
                count += 1;
            };
            if name == "dots" {
                let down = step * 0.866;
                let most = (reach / down).ceil() as i64;
                for row in -most..=most {
                    let shift = if row % 2 == 0 { 0.0 } else { step / 2.0 };
                    for column in -rows..=rows {
                        let (along, aside) = (column as f64 * step + shift, row as f64 * down);
                        dot(
                            &mut data,
                            centre[0] + along * cos - aside * sin,
                            centre[1] + along * sin + aside * cos,
                            f64::from(weight) / 2.0,
                        );
                    }
                }
            } else {
                let many = ((w * h) / (step * step)).round() as i64;
                for _ in 0..many.min(MOST) {
                    let (x, y) = (chance.next() * w, chance.next() * h);
                    let r = f64::from(weight) * (0.5 + 0.5 * chance.next());
                    dot(&mut data, x, y, r);
                }
            }
            return (data, true, count);
        }
        _ => lines(&mut data, turn, &|_, _| 0.0, 2.0 * reach),
    }
    (data, false, count)
}

/// The least a way of putting artwork on a box holds: a line's width
/// and a letter's height. Ours, as round figures to ask a shop about;
/// no shop's.
pub fn least(process: Process) -> [i32; 2] {
    match process {
        Process::Uv | Process::Waterslide | Process::WaterslideMirrored => {
            [LEAST_LINE, LEAST_LETTERS]
        }
        Process::Etch => [250, 1_500],
        Process::Screen => [300, 2_000],
    }
}

/// What a first design prints at the ends of a control's scale: ours,
/// since the circuit gives a control a name and no range.
pub const SCALE_ENDS: [&str; 2] = ["0", "10"];

/// How long a scale's ticks are, and its letters high.
const TICK: i32 = 1_000;
/// How far from a hole's edge a scale's tick stays, or is not drawn:
/// half its own width and a little, ours.
pub const OFF_A_HOLE: i32 = 400;
const SCALE_LETTERS: i32 = 1_800;

fn n(um: i32) -> String {
    let text = format!("{:.3}", f64::from(um) / 1000.0);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

fn esc(text: &str) -> String {
    crate::scene::showable(text)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Whether a text is a colour as it is written here: `#rrggbb`.
pub fn is_colour(text: &str) -> bool {
    text.len() == 7
        && text.starts_with('#')
        && text[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn parts(colour: &str) -> [f64; 3] {
    let part = |from: usize| {
        f64::from(u8::from_str_radix(colour.get(from..from + 2).unwrap_or("00"), 16).unwrap_or(0))
    };
    [part(1), part(3), part(5)]
}

/// How far apart two colours are in lightness, as the ratio a reader's
/// eye goes by (WCAG 2's contrast ratio): 1 is none, 21 is black on
/// white.
pub fn contrast(one: &str, other: &str) -> f64 {
    let light = |colour: &str| {
        let [r, g, b] = parts(colour).map(|part| {
            let part = part / 255.0;
            if part <= 0.039_28 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (light(one), light(other));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// What is taken from an SVG file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    pub view: [i32; 4],
    pub paths: Vec<String>,
    /// What of the file was not taken, to say.
    pub left: Vec<String>,
}

/// Whether a path's data is only a path's data.
fn is_path(data: &str) -> bool {
    !data.trim().is_empty()
        && data.len() <= 60_000
        && data
            .chars()
            .all(|c| c.is_ascii_digit() || " \t\r\n,.+-eEMmLlHhVvCcSsQqTtAaZz".contains(c))
}

/// Reads the shapes of an SVG file: the `d` of each of its paths and its
/// `viewBox`, and nothing else. The file is data: no script, style,
/// link or picture in it is taken or followed, and what is not a path is
/// listed as left.
pub fn import_svg(text: &str) -> Result<Imported, String> {
    if text.len() > 2_000_000 {
        return Err("the file is over 2 MB: too much for a graphic on a panel".to_owned());
    }
    let attribute = |tag: &str, name: &str| -> Option<String> {
        for quote in ['"', '\''] {
            let needle = format!("{name}={quote}");
            let mut from = 0;
            while let Some(found) = tag[from..].find(&needle) {
                let at = from + found;
                // The whole name, and not the end of a longer one.
                let before = tag[..at].chars().next_back();
                if before.is_some_and(|c| c.is_whitespace()) {
                    let rest = &tag[at + needle.len()..];
                    return rest.find(quote).map(|end| rest[..end].to_owned());
                }
                from = at + needle.len();
            }
        }
        None
    };
    let mut view = None;
    let mut paths = Vec::new();
    let mut others: Vec<String> = Vec::new();
    let mut turned = false;
    for piece in text.split('<').skip(1) {
        let Some(end) = piece.find('>') else {
            continue;
        };
        let tag = &piece[..end];
        let name: String = tag
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == ':' || *c == '-')
            .collect();
        if name.is_empty() {
            continue;
        }
        if attribute(tag, "transform").is_some() {
            turned = true;
        }
        match name.as_str() {
            "svg" => {
                let numbers = |text: String| -> Option<Vec<f64>> {
                    text.split(|c: char| c.is_whitespace() || c == ',')
                        .filter(|word| !word.is_empty())
                        .map(|word| word.parse::<f64>().ok())
                        .collect()
                };
                let length = |name: &str| {
                    attribute(tag, name).and_then(|text| {
                        text.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%')
                            .parse::<f64>()
                            .ok()
                    })
                };
                view = attribute(tag, "viewBox")
                    .and_then(numbers)
                    .filter(|found| found.len() == 4)
                    .or_else(|| Some(vec![0.0, 0.0, length("width")?, length("height")?]));
            }
            "path" => match attribute(tag, "d") {
                Some(data) if is_path(&data) => paths.push(data.trim().to_owned()),
                _ => others.push("a path that is not one".to_owned()),
            },
            "g" | "defs" | "title" | "desc" | "metadata" => {}
            other => {
                if !others.iter().any(|known| known == other) {
                    others.push(other.to_owned());
                }
            }
        }
    }
    let view =
        view.ok_or("the file has no `viewBox` and no width and height: not an SVG to read")?;
    if !view
        .iter()
        .all(|value| value.is_finite() && value.abs() < 100_000.0)
        || view[2] <= 0.0
        || view[3] <= 0.0
    {
        return Err("the file's `viewBox` is not a size".to_owned());
    }
    if paths.is_empty() {
        return Err(format!(
            "the file has no path to take{}: draw its shapes as paths (a drawing program's \
             \"object to path\")",
            if others.is_empty() {
                String::new()
            } else {
                format!(" (it has: {})", others.join(", "))
            }
        ));
    }
    if paths.len() > 400 {
        return Err("the file has over 400 paths: too much for a graphic on a panel".to_owned());
    }
    let mut left = Vec::new();
    if !others.is_empty() {
        left.push(format!("not taken, being no path: {}", others.join(", ")));
    }
    if turned {
        left.push(
            "the file moves or turns some of its shapes (`transform`), which is not followed: \
             they are where their own numbers put them"
                .to_owned(),
        );
    }
    Ok(Imported {
        view: [0, 1, 2, 3].map(|index| (view[index] * 1000.0).round() as i32),
        paths,
        left,
    })
}

impl Enclosure {
    /// The colour of the box under its artwork.
    pub fn colour(&self) -> String {
        self.artwork.colour.clone().unwrap_or_else(|| {
            match self.finish.as_deref() {
                Some("painted") => "#3c5a78",
                Some("powder") => "#2f3338",
                Some("anodised") => "#6e7680",
                Some("varnished") => "#9c6b3a",
                _ => "#b4b8bc",
            }
            .to_owned()
        })
    }

    /// The ink of a mark.
    pub fn ink_of(&self, mark: &Mark) -> String {
        mark.colour
            .clone()
            .or_else(|| self.artwork.ink.clone())
            .unwrap_or_else(|| INK.to_owned())
    }

    fn control(&self, what: &str, panel: &str) -> Option<&Item> {
        self.items
            .iter()
            .find(|item| item.what == what && item.panel == panel)
    }

    /// What a mark takes of its panel: left, top, right, bottom. None
    /// for a scale whose control is not on its panel.
    pub fn mark_bounds(&self, mark: &Mark) -> Option<[i32; 4]> {
        Some(match &mark.mark {
            Drawn::Text {
                at,
                text,
                height,
                align,
                turn,
                font,
            } => {
                let wide = text_wide(text, *height, font.as_deref());
                let (left, right) = match align.as_deref() {
                    Some("left") => (0, wide),
                    Some("right") => (-wide, 0),
                    _ => (-wide / 2, wide / 2),
                };
                // Turned, it is somewhere in the circle it sweeps.
                if turn.is_some_and(|turn| turn % 180 != 0) {
                    let reach = left.abs().max(right.abs()).max(*height);
                    [at[0] - reach, at[1] - reach, at[0] + reach, at[1] + reach]
                } else {
                    [at[0] + left, at[1] - height, at[0] + right, at[1]]
                }
            }
            Drawn::Scale { what, radius, .. } => {
                let at = self.control(what, &mark.panel)?.at;
                let reach = radius + TICK;
                let mut all = [at[0] - reach, at[1] - reach, at[0] + reach, at[1] + reach];
                for [l, t, r, b] in self.scale_letters(mark) {
                    all = [all[0].min(l), all[1].min(t), all[2].max(r), all[3].max(b)];
                }
                all
            }
            Drawn::Line { from, to, width } => [
                from[0].min(to[0]) - width / 2,
                from[1].min(to[1]) - width / 2,
                from[0].max(to[0]) + width / 2,
                from[1].max(to[1]) + width / 2,
            ],
            Drawn::Rect { at, size, .. } | Drawn::Graphic { at, size, .. } => [
                at[0] - size[0] / 2,
                at[1] - size[1] / 2,
                at[0] + size[0] / 2,
                at[1] + size[1] / 2,
            ],
            Drawn::Circle { at, radius, .. } => [
                at[0] - radius,
                at[1] - radius,
                at[0] + radius,
                at[1] + radius,
            ],
            // A ground is the whole of its panel.
            Drawn::Image {
                at: Some(at),
                size: Some(size),
                ..
            } => [
                at[0] - size[0] / 2,
                at[1] - size[1] / 2,
                at[0] + size[0] / 2,
                at[1] + size[1] / 2,
            ],
            Drawn::Pattern { .. }
            | Drawn::Gradient { .. }
            | Drawn::Painting { .. }
            | Drawn::Image { .. } => {
                let [w, h] = self.shape.as_ref()?.panel(&mark.panel)?;
                [0, 0, w, h]
            }
        })
    }

    /// A scale's ticks, each from its inner end to its outer, in the
    /// order they go round; and nothing for one that would lie on a
    /// hole of its panel or within [`OFF_A_HOLE`] of one, which is not
    /// drawn: a potentiometer's tab has a hole just where a tick goes.
    pub fn scale_ticks(&self, mark: &Mark) -> Vec<Option<([i32; 2], [i32; 2])>> {
        let Drawn::Scale {
            what,
            radius,
            ticks,
            ..
        } = &mark.mark
        else {
            return Vec::new();
        };
        let Some(control) = self.control(what, &mark.panel) else {
            return Vec::new();
        };
        let holes: Vec<([i32; 2], f64)> = self
            .items
            .iter()
            .filter(|item| item.panel == mark.panel)
            .flat_map(Item::openings)
            .map(|hole| {
                let [w, h] = hole.cut.unwrap_or([hole.drill; 2]);
                (
                    hole.at,
                    f64::from(w).hypot(f64::from(h)).max(f64::from(hole.drill)) / 2.0,
                )
            })
            .map(|(at, reach)| {
                (
                    at,
                    if reach > 0.0 {
                        reach + f64::from(OFF_A_HOLE)
                    } else {
                        0.0
                    },
                )
            })
            .collect();
        (0..*ticks)
            .map(|step| {
                // The ends and the middle are longer.
                let long = step == 0 || step + 1 == *ticks || (ticks % 2 == 1 && step == ticks / 2);
                let reach = radius + if long { TICK } else { TICK * 6 / 10 };
                let (a, b) = (
                    Self::scale_at(control.at, *ticks, step, *radius),
                    Self::scale_at(control.at, *ticks, step, reach),
                );
                let near = |hole: [i32; 2]| {
                    // How far a hole's middle is from the tick's line.
                    let (ax, ay) = (f64::from(a[0]), f64::from(a[1]));
                    let (dx, dy) = (f64::from(b[0]) - ax, f64::from(b[1]) - ay);
                    let (px, py) = (f64::from(hole[0]) - ax, f64::from(hole[1]) - ay);
                    let along =
                        ((px * dx + py * dy) / (dx * dx + dy * dy).max(1.0)).clamp(0.0, 1.0);
                    (px - along * dx).hypot(py - along * dy)
                };
                (!holes.iter().any(|(at, reach)| near(*at) < *reach)).then_some((a, b))
            })
            .collect()
    }

    /// What a pattern that keeps clear keeps clear of, as shapes to
    /// mask it with: everything on its panel with what covers it, every
    /// hole, and every other mark that is no ground, each so much
    /// larger.
    fn kept_clear(&self, ground: &Mark, clear: i32) -> String {
        let mut svg = String::new();
        let mut round = |at: [i32; 2], radius: i32| {
            let _ = write!(
                svg,
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"#000000\"/>",
                n(at[0]),
                n(at[1]),
                n(radius + clear)
            );
        };
        for item in self.items.iter().filter(|item| item.panel == ground.panel) {
            let reach = item.cover().max(item.drill()) / 2;
            if reach > 0 {
                round(item.at, reach);
            }
            // And every hole it is: a tab's, an ear's, a vent's.
            for hole in item.openings() {
                if hole.cut.is_none() && hole.drill > 0 && hole.at != item.at {
                    round(hole.at, hole.drill / 2);
                }
            }
        }
        let mut boxes: Vec<[i32; 4]> = self
            .items
            .iter()
            .filter(|item| item.panel == ground.panel)
            .filter_map(|item| {
                let [w, h] = item.cut()?;
                Some([
                    item.at[0] - w / 2,
                    item.at[1] - h / 2,
                    item.at[0] + w / 2,
                    item.at[1] + h / 2,
                ])
            })
            .collect();
        for mark in &self.artwork.marks {
            if mark.panel != ground.panel || mark.mark.is_ground() {
                continue;
            }
            if let Drawn::Scale { what, radius, .. } = &mark.mark {
                if let Some(control) = self.control(what, &mark.panel) {
                    round(control.at, radius + TICK);
                }
                boxes.extend(self.scale_letters(mark));
            } else if let Some(bounds) = self.mark_bounds(mark) {
                boxes.push(bounds);
            }
        }
        for [l, t, r, b] in boxes {
            let _ = write!(
                svg,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#000000\"/>",
                n(l - clear),
                n(t - clear),
                n(r - l + 2 * clear),
                n(b - t + 2 * clear)
            );
        }
        svg
    }

    /// Where on its panel a step of a scale is, so far from its control.
    fn scale_at(at: [i32; 2], ticks: u32, step: u32, reach: i32) -> [i32; 2] {
        // From seven o'clock round by twelve to five.
        let part = if ticks > 1 {
            f64::from(step) / f64::from(ticks - 1)
        } else {
            0.5
        };
        let angle = (f64::from(-SWEEP) / 2.0 + f64::from(SWEEP) * part).to_radians();
        [
            (f64::from(at[0]) + f64::from(reach) * angle.sin()).round() as i32,
            (f64::from(at[1]) - f64::from(reach) * angle.cos()).round() as i32,
        ]
    }

    /// What the words at a scale's ends take of the panel.
    pub fn scale_letters(&self, mark: &Mark) -> Vec<[i32; 4]> {
        let Drawn::Scale {
            what,
            radius,
            ticks,
            from,
            to,
        } = &mark.mark
        else {
            return Vec::new();
        };
        let Some(control) = self.control(what, &mark.panel) else {
            return Vec::new();
        };
        [(0, from), (ticks.saturating_sub(1), to)]
            .into_iter()
            .filter_map(|(step, words)| {
                let wide = i32::try_from(words.as_ref()?.chars().count()).unwrap_or(60)
                    * SCALE_LETTERS
                    * 6
                    / 10;
                let [x, y] = Self::scale_at(
                    control.at,
                    *ticks,
                    step,
                    radius + TICK + 600 + SCALE_LETTERS / 2,
                );
                Some([
                    x - wide / 2,
                    y - SCALE_LETTERS / 2,
                    x + wide / 2,
                    y + SCALE_LETTERS / 2,
                ])
            })
            .collect()
    }

    /// A mark as SVG, in millimetres on its panel, in one colour. A
    /// picture that may be cut is drawn through a clip the size of its
    /// panel, which cuts it at the panel's edge: so it is in every
    /// drawing and every file made of it. The clip has a name of its
    /// own for each ink the mark is drawn in.
    pub fn mark_svg(&self, mark: &Mark, ink: &str) -> String {
        let drawn = self.mark_whole(mark, ink);
        match self.shape.as_ref().and_then(|s| s.panel(&mark.panel)) {
            Some([w, h]) if mark.is_cut() && !drawn.is_empty() => {
                let name = format!("cut-{}-{}", mark.id, ink.trim_start_matches('#'));
                format!(
                    "<clipPath id=\"{name}\"><rect width=\"{}\" height=\"{}\"/></clipPath>\
                     <g clip-path=\"url(#{name})\">{drawn}</g>",
                    n(w),
                    n(h)
                )
            }
            _ => drawn,
        }
    }

    /// A mark as it is where nothing cuts it.
    fn mark_whole(&self, mark: &Mark, ink: &str) -> String {
        let mut svg = String::new();
        match &mark.mark {
            Drawn::Text {
                at,
                text,
                height,
                align,
                turn,
                font,
            } => {
                let turned = turn
                    .filter(|turn| turn % 360 != 0)
                    .map_or_else(String::new, |turn| {
                        format!(" transform=\"rotate({turn} {} {})\"", n(at[0]), n(at[1]))
                    });
                if font.as_deref() == Some("deco") {
                    // Strokes of our own: paths wherever it goes.
                    let wide = letters::width(text, *height);
                    let left = match align.as_deref() {
                        Some("left") => at[0],
                        Some("right") => at[0] - wide,
                        _ => at[0] - wide / 2,
                    };
                    let mut data = String::new();
                    for stroke in letters::strokes(text, [left, at[1]], *height) {
                        for (index, [x, y]) in stroke.iter().enumerate() {
                            data.push(if index == 0 { 'M' } else { 'L' });
                            data.push_str(&n(*x));
                            data.push(' ');
                            data.push_str(&n(*y));
                        }
                    }
                    let _ = write!(
                        svg,
                        "<path d=\"{data}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"{}\" \
                         stroke-linecap=\"round\" stroke-linejoin=\"round\"{turned}/>",
                        n(height * letters::WEIGHT / 1000)
                    );
                    return svg;
                }
                let anchor = match align.as_deref() {
                    Some("left") => "start",
                    Some("right") => "end",
                    _ => "middle",
                };
                let _ = write!(
                    svg,
                    "<text x=\"{}\" y=\"{}\" font-size=\"{}\" text-anchor=\"{anchor}\" \
                     fill=\"{ink}\"{turned}>{}</text>",
                    n(at[0]),
                    n(at[1]),
                    n(*height),
                    esc(text)
                );
            }
            Drawn::Scale {
                what,
                radius,
                ticks,
                from,
                to,
            } => {
                let Some(control) = self.control(what, &mark.panel) else {
                    return svg;
                };
                let at = |step: u32, reach: i32| Self::scale_at(control.at, *ticks, step, reach);
                let mut d = String::new();
                for (a, b) in self.scale_ticks(mark).into_iter().flatten() {
                    let _ = write!(d, "M{} {}L{} {}", n(a[0]), n(a[1]), n(b[0]), n(b[1]));
                }
                let _ = write!(
                    svg,
                    "<path d=\"{d}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"0.3\" \
                     stroke-linecap=\"round\"/>"
                );
                for (step, words) in [(0, from), (ticks.saturating_sub(1), to)] {
                    let Some(words) = words else {
                        continue;
                    };
                    let [x, y] = at(step, radius + TICK + 600 + SCALE_LETTERS / 2);
                    let _ = write!(
                        svg,
                        "<text x=\"{}\" y=\"{}\" font-size=\"{}\" text-anchor=\"middle\" \
                         fill=\"{ink}\">{}</text>",
                        n(x),
                        n(y + SCALE_LETTERS * 35 / 100),
                        n(SCALE_LETTERS),
                        esc(words)
                    );
                }
            }
            Drawn::Line { from, to, width } => {
                let _ = write!(
                    svg,
                    "<path d=\"M{} {}L{} {}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"{}\" \
                     stroke-linecap=\"round\"/>",
                    n(from[0]),
                    n(from[1]),
                    n(to[0]),
                    n(to[1]),
                    n(*width)
                );
            }
            Drawn::Rect { at, size, width } => {
                let paint = match width {
                    Some(width) => {
                        format!(
                            "fill=\"none\" stroke=\"{ink}\" stroke-width=\"{}\"",
                            n(*width)
                        )
                    }
                    None => format!("fill=\"{ink}\""),
                };
                let _ = write!(
                    svg,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" {paint}/>",
                    n(at[0] - size[0] / 2),
                    n(at[1] - size[1] / 2),
                    n(size[0]),
                    n(size[1])
                );
            }
            Drawn::Circle { at, radius, width } => {
                let paint = match width {
                    Some(width) => {
                        format!(
                            "fill=\"none\" stroke=\"{ink}\" stroke-width=\"{}\"",
                            n(*width)
                        )
                    }
                    None => format!("fill=\"{ink}\""),
                };
                let _ = write!(
                    svg,
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" {paint}/>",
                    n(at[0]),
                    n(at[1]),
                    n(*radius)
                );
            }
            Drawn::Graphic {
                at,
                size,
                view,
                paths,
                ..
            } => {
                let (sx, sy) = (
                    f64::from(size[0]) / f64::from(view[2].max(1)),
                    f64::from(size[1]) / f64::from(view[3].max(1)),
                );
                let _ = write!(
                    svg,
                    "<g transform=\"translate({} {}) scale({sx:.6} {sy:.6}) translate({} {})\" \
                     fill=\"{ink}\" fill-rule=\"evenodd\">",
                    n(at[0] - size[0] / 2),
                    n(at[1] - size[1] / 2),
                    n(-view[0]),
                    n(-view[1])
                );
                for path in paths {
                    let _ = write!(svg, "<path d=\"{}\"/>", esc(path));
                }
                svg.push_str("</g>");
            }
            Drawn::Pattern {
                pattern: name,
                pitch,
                weight,
                turn,
                seed,
                clear,
            } => {
                let Some(size) = self.shape.as_ref().and_then(|s| s.panel(&mark.panel)) else {
                    return svg;
                };
                let (data, filled, _) =
                    pattern(name, size, *pitch, turn.unwrap_or(0), *seed, *weight);
                let drawn = if filled {
                    format!("<path d=\"{data}\" fill=\"{ink}\"/>")
                } else {
                    format!(
                        "<path d=\"{data}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"{}\" \
                         stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                        n(*weight)
                    )
                };
                match clear {
                    Some(clear) => {
                        // A name of its own for each time it is drawn.
                        let name = format!("clear-{}-{}", mark.id, ink.trim_start_matches('#'));
                        let _ = write!(
                            svg,
                            "<mask id=\"{name}\" maskUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" \
                             width=\"{w}\" height=\"{h}\"><rect width=\"{w}\" height=\"{h}\" \
                             fill=\"#ffffff\"/>{}</mask><g mask=\"url(#{name})\">{drawn}</g>",
                            self.kept_clear(mark, *clear),
                            w = n(size[0]),
                            h = n(size[1])
                        );
                    }
                    None => svg.push_str(&drawn),
                }
            }
            Drawn::Painting {
                view,
                window,
                turn,
                shapes,
                ..
            } => {
                let Some([w, h]) = self.shape.as_ref().and_then(|s| s.panel(&mark.panel)) else {
                    return svg;
                };
                if ink != self.ink_of(mark) {
                    let _ = write!(
                        svg,
                        "<rect width=\"{}\" height=\"{}\" fill=\"{ink}\"/>",
                        n(w),
                        n(h)
                    );
                    return svg;
                }
                // A sheet of its own in the panel, cut at the panel's
                // edge; turned for a side of a wrap.
                let seen = window.unwrap_or(*view);
                let (placed, [across, down]) = match turn.unwrap_or(0).rem_euclid(360) {
                    90 => (format!("translate({} 0) rotate(90)", n(w)), [h, w]),
                    180 => (format!("translate({} {}) rotate(180)", n(w), n(h)), [w, h]),
                    270 => (format!("translate(0 {}) rotate(-90)", n(h)), [h, w]),
                    _ => (String::new(), [w, h]),
                };
                let _ = write!(
                    svg,
                    "<g{}><svg width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\" \
                     preserveAspectRatio=\"xMidYMid slice\">",
                    if placed.is_empty() {
                        String::new()
                    } else {
                        format!(" transform=\"{placed}\"")
                    },
                    n(across),
                    n(down),
                    n(seen[0]),
                    n(seen[1]),
                    n(seen[2]),
                    n(seen[3])
                );
                for shape in shapes {
                    svg.push_str(&paint::shape_svg(shape));
                }
                svg.push_str("</svg></g>");
            }
            Drawn::Image { file, at, size, .. } => {
                let Some([w, h]) = self.shape.as_ref().and_then(|s| s.panel(&mark.panel)) else {
                    return svg;
                };
                let [x, y, across, down] = match (at, size) {
                    (Some(at), Some(size)) => {
                        [at[0] - size[0] / 2, at[1] - size[1] / 2, size[0], size[1]]
                    }
                    _ => [0, 0, w, h],
                };
                let place = format!(
                    "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
                    n(x),
                    n(y),
                    n(across),
                    n(down)
                );
                match self.images.get(file) {
                    // In another ink than its own it is that ink all
                    // over: the white a printer lays under it.
                    _ if ink != self.ink_of(mark) => {
                        let _ = write!(svg, "<rect {place} fill=\"{ink}\"/>");
                    }
                    Some(bytes) => {
                        let kind = if file.ends_with(".png") {
                            "png"
                        } else {
                            "jpeg"
                        };
                        let _ = write!(
                            svg,
                            "<image {place} preserveAspectRatio=\"xMidYMid slice\" \
                             href=\"data:image/{kind};base64,{}\"/>",
                            paint::base64(bytes)
                        );
                    }
                    // A picture whose file is not there is where it
                    // would be, and says so.
                    None => {
                        let _ = write!(
                            svg,
                            "<rect {place} fill=\"#808080\"/><path d=\"M{} {}L{} {}M{} {}L{} {}\" \
                             stroke=\"#ffffff\" stroke-width=\"0.3\"/>",
                            n(x),
                            n(y),
                            n(x + across),
                            n(y + down),
                            n(x + across),
                            n(y),
                            n(x),
                            n(y + down)
                        );
                    }
                }
            }
            Drawn::Gradient { to, turn } => {
                let Some([w, h]) = self.shape.as_ref().and_then(|s| s.panel(&mark.panel)) else {
                    return svg;
                };
                // Drawn in another ink than its own it is that ink all
                // over: the white a printer lays under it.
                if ink != self.ink_of(mark) {
                    let _ = write!(
                        svg,
                        "<rect width=\"{}\" height=\"{}\" fill=\"{ink}\"/>",
                        n(w),
                        n(h)
                    );
                    return svg;
                }
                let (sin, cos) = f64::from(turn.unwrap_or(0)).to_radians().sin_cos();
                let (dx, dy) = (-sin, cos);
                let half = (dx.abs() * f64::from(w) + dy.abs() * f64::from(h)) / 2.0;
                let end = |sign: f64| {
                    [
                        n((f64::from(w) / 2.0 + sign * dx * half).round() as i32),
                        n((f64::from(h) / 2.0 + sign * dy * half).round() as i32),
                    ]
                };
                let (from, till) = (end(-1.0), end(1.0));
                let name = format!("fade-{}", mark.id);
                let _ = write!(
                    svg,
                    "<defs><linearGradient id=\"{name}\" gradientUnits=\"userSpaceOnUse\" \
                     x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"><stop offset=\"0\" \
                     stop-color=\"{ink}\"/><stop offset=\"1\" stop-color=\"{to}\"/>\
                     </linearGradient></defs><rect width=\"{}\" height=\"{}\" \
                     fill=\"url(#{name})\"/>",
                    from[0],
                    from[1],
                    till[0],
                    till[1],
                    n(w),
                    n(h)
                );
            }
        }
        svg
    }

    /// What is wrong with the artwork as it is written, whatever is on
    /// the panels.
    pub fn art_problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        let art = &self.artwork;
        for (name, colour) in [("the box's colour", &art.colour), ("the ink", &art.ink)] {
            if colour.as_deref().is_some_and(|colour| !is_colour(colour)) {
                found.push(format!("{name} is written as `#rrggbb`"));
            }
        }
        let length = |value: i32| (1..=1_000_000).contains(&value);
        let place = |at: &[i32; 2]| {
            at.iter()
                .all(|value| (-1_000_000..=1_000_000).contains(value))
        };
        let words = |text: &str| {
            !text.is_empty() && text.chars().count() <= 60 && !text.chars().any(char::is_control)
        };
        for (name, colour) in &art.palette {
            let named = name.len() <= 24
                && name.starts_with(|c: char| c.is_ascii_lowercase())
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                && name != "none";
            if !named {
                found.push(format!(
                    "a colour's name is small letters, digits and `-`, at most 24, and not \
                     `none`: not `{name}`"
                ));
            }
            if !is_colour(colour) {
                found.push(format!("the palette's `{name}` is written as `#rrggbb`"));
            }
        }
        if let Some(brief) = &art.brief {
            for text in [&brief.said, &brief.subject, &brief.mood]
                .into_iter()
                .flatten()
            {
                if text.is_empty() || text.len() > 400 || text.chars().any(char::is_control) {
                    found.push("a brief's words are one line of at most 400 letters".to_owned());
                }
            }
            if let Some(dominant) = &brief.dominant
                && !paint::FAMILIES.contains(&dominant.as_str())
            {
                found.push(format!(
                    "`{dominant}` is no family of colour; there are: {}",
                    paint::FAMILIES.join(", ")
                ));
            }
        }
        for (index, mark) in art.marks.iter().enumerate() {
            let id = &mark.id;
            if id.is_empty()
                || id.len() > 40
                || !id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                found.push(format!(
                    "a mark's name is letters, digits, `-` and `_`, at most 40: not `{id}`"
                ));
                continue;
            }
            if art.marks[..index].iter().any(|other| &other.id == id) {
                found.push(format!("two marks are called `{id}`"));
            }
            if !super::PANELS.contains(&mark.panel.as_str()) {
                found.push(format!("the mark `{id}` is on no panel there is"));
            }
            if mark
                .colour
                .as_deref()
                .is_some_and(|colour| !is_colour(colour))
            {
                found.push(format!("the colour of `{id}` is written as `#rrggbb`"));
            }
            let good = match &mark.mark {
                Drawn::Text {
                    at,
                    text,
                    height,
                    align,
                    turn,
                    font,
                } => {
                    if let Some(font) = font
                        && !letters::FONTS.iter().any(|(known, _)| known == font)
                    {
                        found.push(format!(
                            "`{font}` is no lettering; there are: {}",
                            letters::FONTS.map(|(known, _)| known).join(", ")
                        ));
                    }
                    if font.as_deref() == Some("deco") {
                        let lacks = letters::unwritten(text);
                        if !lacks.is_empty() {
                            found.push(format!(
                                "the `deco` lettering has no {}: `{id}` cannot be written in it",
                                lacks
                                    .iter()
                                    .map(|sign| format!("`{sign}`"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ));
                        }
                    }
                    place(at)
                        && words(text)
                        && (100..=100_000).contains(height)
                        && align
                            .as_deref()
                            .is_none_or(|align| matches!(align, "left" | "middle" | "right"))
                        && turn.is_none_or(|turn| (-360..=360).contains(&turn))
                }
                Drawn::Pattern {
                    pattern: name,
                    pitch,
                    weight,
                    turn,
                    clear,
                    ..
                } => {
                    if !PATTERNS.iter().any(|(known, _)| known == name) {
                        found.push(format!(
                            "`{name}` is no pattern; there are: {}",
                            PATTERNS.map(|(known, _)| known).join(", ")
                        ));
                    }
                    (300..=100_000).contains(pitch)
                        && (50..=50_000).contains(weight)
                        && weight < pitch
                        && turn.is_none_or(|turn| (-360..=360).contains(&turn))
                        && clear.is_none_or(|clear| (0..=20_000).contains(&clear))
                }
                Drawn::Gradient { to, turn } => {
                    is_colour(to) && turn.is_none_or(|turn| (-360..=360).contains(&turn))
                }
                Drawn::Painting {
                    view,
                    window,
                    turn,
                    shapes,
                    source,
                } => {
                    if let Some(problem) = shapes.iter().find_map(paint::shape_problem) {
                        found.push(format!("in the painting `{id}`: {problem}"));
                    }
                    let sheet = |v: &[i32; 4]| {
                        v[2] > 0 && v[3] > 0 && v.iter().all(|x| x.abs() <= 100_000_000)
                    };
                    sheet(view)
                        && window.as_ref().is_none_or(sheet)
                        && turn.is_none_or(|turn| matches!(turn, 0 | 90 | 180 | 270))
                        && !shapes.is_empty()
                        && shapes.len() <= paint::MOST_SHAPES
                        && words(source)
                }
                Drawn::Image {
                    file,
                    pixels,
                    at,
                    size,
                    source,
                } => {
                    is_picture_name(file)
                        && pixels.iter().all(|side| (1..=20_000).contains(side))
                        && at.is_some() == size.is_some()
                        && at.as_ref().is_none_or(place)
                        && size.is_none_or(|size| {
                            size.iter().all(|side| (100..=2_000_000).contains(side))
                        })
                        && words(source)
                }
                Drawn::Scale {
                    what,
                    radius,
                    ticks,
                    from,
                    to,
                } => {
                    !what.is_empty()
                        && (1_000..=100_000).contains(radius)
                        && (2..=101).contains(ticks)
                        && from.as_deref().is_none_or(words)
                        && to.as_deref().is_none_or(words)
                }
                Drawn::Line { from, to, width } => {
                    place(from) && place(to) && from != to && (10..=50_000).contains(width)
                }
                Drawn::Rect { at, size, width } => {
                    place(at)
                        && size.iter().all(|value| length(*value))
                        && width.is_none_or(|width| (10..=50_000).contains(&width))
                }
                Drawn::Circle { at, radius, width } => {
                    place(at)
                        && length(*radius)
                        && width.is_none_or(|width| (10..=50_000).contains(&width))
                }
                Drawn::Graphic {
                    at,
                    size,
                    view,
                    paths,
                    source,
                } => {
                    place(at)
                        && size.iter().all(|value| length(*value))
                        && view[2] > 0
                        && view[3] > 0
                        && !paths.is_empty()
                        && paths.len() <= 400
                        && paths.iter().all(|path| is_path(path))
                        && source.chars().count() <= 120
                        && !source.chars().any(char::is_control)
                }
            };
            if !good {
                let kind = mark.mark.kind();
                found.push(format!(
                    "the mark `{id}` is not {} {kind} as one is written",
                    if kind == "image" { "an" } else { "a" }
                ));
            }
            if mark.may_be_cut && !mark.mark.may_be_cut() {
                let kind = mark.mark.kind();
                found.push(format!(
                    "the mark `{id}` is said to be a picture that may be cut, and {} {kind} is \
                     not one: a graphic is, and a rectangle or a circle that is filled",
                    if kind == "image" { "an" } else { "a" }
                ));
            }
        }
        found
    }

    /// What of the artwork cannot stay as it is on this box: a mark over
    /// an edge, under a knob or a nut, too small to print, or not to be
    /// read against the box. And what to know.
    pub fn art_check(&self, faults: &mut Vec<String>, notes: &mut Vec<String>) {
        let Some(shape) = &self.shape else {
            return;
        };
        let ground = self.colour();
        for mark in &self.artwork.marks {
            let id = &mark.id;
            let Some([w, h]) = shape.panel(&mark.panel) else {
                faults.push(format!(
                    "the mark `{id}` is on the {}, and the box has no such panel",
                    mark.panel
                ));
                continue;
            };
            if mark.mark.is_ground() {
                self.ground_check(mark, [w, h], faults, notes);
                continue;
            }
            let ticks = self.scale_ticks(mark);
            let left_out = ticks.iter().filter(|tick| tick.is_none()).count();
            if left_out > 0 {
                notes.push(format!(
                    "the scale `{}` is drawn without {left_out} of its {} ticks, which would lie \
                     on a hole",
                    mark.id,
                    ticks.len()
                ));
            }
            let Some([left, top, right, bottom]) = self.mark_bounds(mark) else {
                if let Drawn::Scale { what, .. } = &mark.mark {
                    faults.push(format!(
                        "the scale `{id}` is round {what}, and {what} is not on the {}",
                        mark.panel
                    ));
                }
                continue;
            };
            if mark.is_cut() {
                self.cut_check(mark, [left, top, right, bottom], [w, h], faults, notes);
            } else if left < SAFE || top < SAFE || right > w - SAFE || bottom > h - SAFE {
                faults.push(format!(
                    "the mark `{id}` is within {} of the edge of the {}, or over it",
                    said(SAFE),
                    mark.panel
                ));
            }
            // Under what covers the panel: a knob, or a nut and washer.
            // A scale is a ring of ticks and the words at its ends; the
            // rest are what they take of the panel.
            let (ring, boxes) = match &mark.mark {
                Drawn::Scale { what, radius, .. } => (
                    self.control(what, &mark.panel)
                        .map(|control| (control.at, radius + TICK, what.as_str(), *radius)),
                    self.scale_letters(mark),
                ),
                _ => (None, vec![[left, top, right, bottom]]),
            };
            for item in self
                .items
                .iter()
                .filter(|item| item.panel == mark.panel && !mark.is_cut())
            {
                let reach = item.cover() / 2;
                if reach == 0 {
                    continue;
                }
                let squared = |by: [i32; 2]| i64::from(by[0]).pow(2) + i64::from(by[1]).pow(2);
                let mut under = boxes.iter().any(|[l, t, r, b]| {
                    squared([
                        item.at[0].clamp(*l, *r) - item.at[0],
                        item.at[1].clamp(*t, *b) - item.at[1],
                    ]) < i64::from(reach).pow(2)
                });
                if let Some((at, out, what, radius)) = ring {
                    under |= if what == item.what {
                        // Its own control's knob is inside it.
                        radius < reach
                    } else {
                        squared([item.at[0] - at[0], item.at[1] - at[1]])
                            < i64::from(out + reach).pow(2)
                    };
                }
                if under {
                    faults.push(format!(
                        "the mark `{id}` on the {} is under {}",
                        mark.panel,
                        item.covered_by()
                    ));
                }
            }
            match &mark.mark {
                Drawn::Text { height, .. } if *height < LEAST_LETTERS => faults.push(format!(
                    "the letters of `{id}` are {} high: under {}, too small to print",
                    said(*height),
                    said(LEAST_LETTERS)
                )),
                Drawn::Text {
                    height,
                    font: Some(font),
                    ..
                } if font == "deco" && height * letters::WEIGHT / 1000 < LEAST_LINE => {
                    faults.push(format!(
                        "the strokes of `{id}` are {} wide: under {}, too thin to print",
                        said(height * letters::WEIGHT / 1000),
                        said(LEAST_LINE)
                    ));
                }
                Drawn::Line { width, .. }
                | Drawn::Rect {
                    width: Some(width), ..
                }
                | Drawn::Circle {
                    width: Some(width), ..
                } if *width < LEAST_LINE => faults.push(format!(
                    "the line of `{id}` is {} wide: under {}, too thin to print",
                    said(*width),
                    said(LEAST_LINE)
                )),
                _ => {}
            }
            let ink = self.ink_of(mark);
            // What it lies on: the grounds under it, or the box.
            let under: Vec<&Mark> = self
                .artwork
                .marks
                .iter()
                .take_while(|other| other.id != mark.id)
                .filter(|other| other.panel == mark.panel && other.mark.is_ground())
                .collect();
            let mut on_box = true;
            for other in under {
                let of = self.ink_of(other);
                match &other.mark {
                    Drawn::Gradient { to, .. } => {
                        on_box = false;
                        for end in [&of, to] {
                            if contrast(&ink, end) < 2.5 {
                                faults.push(format!(
                                    "the mark `{id}` is {ink} on the gradient `{}` where it is \
                                     {end}: too alike to be read",
                                    other.id
                                ));
                                break;
                            }
                        }
                    }
                    // What a mark on a painting can be read against is
                    // seen in the picture, not worked out from shapes.
                    Drawn::Painting { .. } | Drawn::Image { at: None, .. } => on_box = false,
                    Drawn::Pattern { clear: None, .. } if contrast(&ink, &of) < 2.5 => {
                        faults.push(format!(
                            "the mark `{id}` is {ink} and the pattern `{}` of {of} runs under \
                             it: too alike to be read; give the pattern a `clear`",
                            other.id
                        ));
                    }
                    _ => {}
                }
            }
            if on_box && contrast(&ink, &ground) < 2.5 {
                faults.push(format!(
                    "the mark `{id}` is {ink} on a box of {ground}: too alike to be read"
                ));
            }
        }
        if !self.artwork.marks.is_empty() {
            notes.push(format!(
                "the artwork takes a control's knob to be {} across, and letters of {} and lines \
                 of {} to be the least a printer holds: ask whoever prints it",
                said(KNOB),
                said(LEAST_LETTERS),
                said(LEAST_LINE)
            ));
        }
    }

    /// What there is to say of a picture that may be cut: what of it
    /// the panel's edge cuts off and what lies under what is on the
    /// panel, as notes, each with how much of the rectangle the mark
    /// takes that is, counted at [`CUT_GRID`] places each way. Nothing
    /// of it left to see is a fault.
    fn cut_check(
        &self,
        mark: &Mark,
        [left, top, right, bottom]: [i32; 4],
        [w, h]: [i32; 2],
        faults: &mut Vec<String>,
        notes: &mut Vec<String>,
    ) {
        let (id, panel) = (&mark.id, &mark.panel);
        let covers: Vec<(&Item, i64)> = self
            .items
            .iter()
            .filter(|item| &item.panel == panel)
            .map(|item| (item, i64::from(item.cover().max(item.drill()) / 2)))
            .filter(|(_, reach)| *reach > 0)
            .collect();
        let mut under = vec![false; covers.len()];
        let (mut on, mut hidden) = (0_i64, 0_i64);
        let place = |from: i32, to: i32, step: i64| {
            // The middle of each of the grid's cells.
            i64::from(from) + (i64::from(to) - i64::from(from)) * (2 * step + 1) / (2 * CUT_GRID)
        };
        for row in 0..CUT_GRID {
            for column in 0..CUT_GRID {
                let (x, y) = (place(left, right, column), place(top, bottom, row));
                if x < 0 || y < 0 || x >= i64::from(w) || y >= i64::from(h) {
                    continue;
                }
                on += 1;
                let mut covered = false;
                for (index, (item, reach)) in covers.iter().enumerate() {
                    let (dx, dy) = (x - i64::from(item.at[0]), y - i64::from(item.at[1]));
                    if dx * dx + dy * dy < reach * reach {
                        under[index] = true;
                        covered = true;
                    }
                }
                hidden += i64::from(covered);
            }
        }
        let by: Vec<String> = covers
            .iter()
            .zip(&under)
            .filter(|(_, under)| **under)
            .map(|((item, _), _)| item.covered_by())
            .collect();
        // A part too small to count is still said: never nothing.
        let share = |part: i64, of: i64| (100 * part + of / 2) / of.max(1);
        let about = |part: i64, of: i64| match share(part, of) {
            0 => "under 1 %".to_owned(),
            share => format!("about {share} %"),
        };
        if on == 0 {
            faults.push(format!(
                "the mark `{id}` is wholly off the {panel}: nothing of it is seen"
            ));
            return;
        }
        if hidden == on {
            faults.push(format!(
                "the mark `{id}` on the {panel} is wholly under {}: nothing of it is seen",
                by.join(", ")
            ));
            return;
        }
        let all = CUT_GRID * CUT_GRID;
        if on < all {
            let edges: Vec<&str> = [
                (left < 0, "left"),
                (top < 0, "top"),
                (right > w, "right"),
                (bottom > h, "bottom"),
            ]
            .iter()
            .filter(|(over, _)| *over)
            .map(|(_, edge)| *edge)
            .collect();
            notes.push(format!(
                "the mark `{id}` runs over the {} of the {panel} and is cut there: {} of the \
                 rectangle it takes is off the panel",
                match edges.as_slice() {
                    [one] => format!("{one} edge"),
                    many => format!("{} edges", many.join(" and ")),
                },
                about(all - on, all)
            ));
        }
        if hidden > 0 {
            notes.push(format!(
                "the mark `{id}` on the {panel} goes under {}: {} of the rectangle it takes \
                 on the panel is not seen",
                by.join(", "),
                about(hidden, on)
            ));
        }
    }

    /// What of a ground cannot stay as it is.
    fn ground_check(
        &self,
        mark: &Mark,
        size: [i32; 2],
        faults: &mut Vec<String>,
        notes: &mut Vec<String>,
    ) {
        // What of a painting is not seen: under what is on the panel.
        if mark.mark.covers() {
            let hidden: Vec<String> = self
                .items
                .iter()
                .filter(|item| item.panel == mark.panel && item.cover().max(item.drill()) > 0)
                .map(|item| item.what.clone())
                .collect();
            if !hidden.is_empty() {
                let area: f64 = self
                    .items
                    .iter()
                    .filter(|item| item.panel == mark.panel)
                    .map(|item| {
                        let across = f64::from(item.cover().max(item.drill()));
                        std::f64::consts::FRAC_PI_4 * across * across
                    })
                    .sum();
                notes.push(format!(
                    "the {} `{}` goes under {}: about {:.0} % of the {} is not seen, and \
                     nothing of it is where a hole is",
                    mark.mark.kind(),
                    mark.id,
                    hidden.join(", "),
                    100.0 * area / (f64::from(size[0]) * f64::from(size[1])),
                    mark.panel
                ));
            }
        }
        if let Drawn::Image { file, .. } = &mark.mark {
            let ppi = self.ppi(mark).unwrap_or(0.0);
            if !self.images.contains_key(file) {
                faults.push(format!(
                    "the picture of `{}` is not in the project's `art/` ({file}): bring it in \
                     again with `daudio enclosure art image`",
                    mark.id
                ));
            }
            if ppi < LEAST_PPI {
                faults.push(format!(
                    "the image `{}` comes to {ppi:.0} pixels to an inch at full size: under \
                     {LEAST_PPI:.0}, its pixels would show",
                    mark.id
                ));
            } else {
                notes.push(format!(
                    "the image `{}` comes to {ppi:.0} pixels to an inch at full size{}",
                    mark.id,
                    if ppi < PRINT_PPI {
                        format!(": under the {PRINT_PPI:.0} a print is taken to want")
                    } else {
                        String::new()
                    }
                ));
            }
        }
        let id = &mark.id;
        let kind = mark.mark.kind();
        // What it would hide: a mark that is no ground and lies under it.
        let hidden: Vec<&str> = self
            .artwork
            .marks
            .iter()
            .take_while(|other| other.id != mark.id)
            .filter(|other| other.panel == mark.panel && !other.mark.is_ground())
            .map(|other| other.id.as_str())
            .collect();
        if !hidden.is_empty() {
            faults.push(format!(
                "the {kind} `{id}` lies over {}: put it under them (`art_order`, to the back)",
                hidden.join(", ")
            ));
        }
        if let Drawn::Pattern {
            pattern: name,
            pitch,
            weight,
            turn,
            seed,
            ..
        } = &mark.mark
        {
            if *weight < LEAST_LINE {
                faults.push(format!(
                    "the pattern `{id}` is drawn {} wide: under {}, too thin to print",
                    said(*weight),
                    said(LEAST_LINE)
                ));
            }
            if pitch - weight < LEAST_LINE {
                faults.push(format!(
                    "the pattern `{id}` leaves {} between its lines: under {}, they run together",
                    said(pitch - weight),
                    said(LEAST_LINE)
                ));
            }
            // Counted before it is drawn: rows across the panel, or dots
            // over it.
            let rows = i64::from(size[0].max(size[1])) / i64::from((*pitch).max(1));
            let many = if matches!(name.as_str(), "dots" | "noise") {
                rows * rows
            } else {
                pattern(name, size, *pitch, turn.unwrap_or(0), *seed, *weight).2
            };
            if many > MOST {
                faults.push(format!(
                    "the pattern `{id}` is about {many} lines or dots: more than {MOST}, too \
                     fine for a panel of this size"
                ));
            }
        }
    }

    /// How many pixels to an inch a picture comes to at the size it is
    /// shown at.
    pub fn ppi(&self, mark: &Mark) -> Option<f64> {
        let Drawn::Image { pixels, size, .. } = &mark.mark else {
            return None;
        };
        let [w, h] = match size {
            Some(size) => *size,
            None => self.shape.as_ref()?.panel(&mark.panel)?,
        };
        // Made as large as covers: the side that is stretched most.
        let per_pixel =
            (f64::from(w) / f64::from(pixels[0])).max(f64::from(h) / f64::from(pixels[1])) / 1000.0;
        Some(25.4 / per_pixel)
    }

    /// The parts of a painting, in the order they are first drawn, each
    /// with how many shapes it is of; shapes of no part are `-`.
    pub fn parts_of(&self, id: &str) -> Vec<(String, usize)> {
        let mut parts: Vec<(String, usize)> = Vec::new();
        let shapes = self.artwork.marks.iter().find_map(|mark| match &mark.mark {
            Drawn::Painting { shapes, .. } if mark.id == id => Some(shapes),
            _ => None,
        });
        for shape in shapes.into_iter().flatten() {
            let name = shape.part.as_deref().unwrap_or("-");
            match parts.iter_mut().find(|(known, _)| known == name) {
                Some((_, count)) => *count += 1,
                None => parts.push((name.to_owned(), 1)),
            }
        }
        parts
    }

    /// Where the sides of a box lie round its top when a painting wraps
    /// them: for each panel asked, the part of the painting's sheet it
    /// shows and how it is turned. The box is unfolded about its top:
    /// the front below it, the back above, the left and the right at
    /// its sides, each joined to the top by its own upper edge; the
    /// sheet is made as large as covers all of that, about its middle.
    pub fn wrap(
        &self,
        view: [i32; 4],
        over: &[String],
    ) -> Result<Vec<(String, [i32; 4], i32)>, String> {
        let (placed, [left, top, right, bottom]) = self.spread(over)?;
        // How many of the sheet's units to a micrometre, so that the
        // sheet covers the unfolded box.
        let [vx, vy, vw, vh] = view.map(f64::from);
        let per = (vw / (right - left)).min(vh / (bottom - top));
        let (ox, oy) = (
            vx + (vw - per * (right - left)) / 2.0,
            vy + (vh - per * (bottom - top)) / 2.0,
        );
        Ok(placed
            .into_iter()
            .map(|(panel, at, turn)| {
                (
                    panel,
                    [
                        (ox + per * (at[0] - left)).round() as i32,
                        (oy + per * (at[1] - top)).round() as i32,
                        (per * at[2]).round().max(1.0) as i32,
                        (per * at[3]).round().max(1.0) as i32,
                    ],
                    turn,
                )
            })
            .collect())
    }

    /// How large the sheet is that a box unfolds to over these panels,
    /// across and down, and where on it each panel lies: its left, its
    /// top, its width and its height there, and how it is turned.
    pub fn unfolded(&self, over: &[String]) -> Result<Unfolded, String> {
        let (placed, [left, top, right, bottom]) = self.spread(over)?;
        Ok(Unfolded {
            size: [(right - left).round() as i32, (bottom - top).round() as i32],
            panels: placed
                .into_iter()
                .map(|(panel, at, turn)| {
                    (
                        panel,
                        [
                            (at[0] - left).round() as i32,
                            (at[1] - top).round() as i32,
                            at[2].round() as i32,
                            at[3].round() as i32,
                        ],
                        turn,
                    )
                })
                .collect(),
        })
    }

    /// The panels asked, each where it lies when the box is unfolded
    /// about its top, in micrometres from the top's own corner, and the
    /// left, top, right and bottom of them all.
    #[allow(clippy::type_complexity)]
    fn spread(&self, over: &[String]) -> Result<(Vec<(String, [f64; 4], i32)>, [f64; 4]), String> {
        let shape = self.shape.as_ref().ok_or("there is no box yet")?;
        let [tw, th] = shape.panel("top").ok_or("the box has no top to wrap")?;
        if over.is_empty() {
            return Err(
                "say which panels the painting wraps: top, front, back, left, right".into(),
            );
        }
        let mut placed: Vec<(String, [f64; 4], i32)> = Vec::new();
        for panel in over {
            let [w, h] = shape.panel_or_refuse(panel)?.map(f64::from);
            let (tw, th) = (f64::from(tw), f64::from(th));
            let (at, turn) = match panel.as_str() {
                "top" => ([0.0, 0.0, tw, th], 0),
                "front" => ([0.0, th, w, h], 0),
                "back" => ([0.0, -h, w, h], 180),
                // A side's own width runs along the top's edge.
                "left" => ([-h, 0.0, h, w], 270),
                "right" => ([tw, 0.0, h, w], 90),
                other => {
                    return Err(format!(
                        "a painting wraps the top, the front, the back, the left and the \
                         right: not the {other}"
                    ));
                }
            };
            if placed.iter().any(|(known, _, _)| known == panel) {
                return Err(format!("the {panel} is said twice"));
            }
            placed.push((panel.clone(), at, turn));
        }
        let left = placed
            .iter()
            .map(|(_, at, _)| at[0])
            .fold(f64::MAX, f64::min);
        let top = placed
            .iter()
            .map(|(_, at, _)| at[1])
            .fold(f64::MAX, f64::min);
        let right = placed
            .iter()
            .map(|(_, at, _)| at[0] + at[2])
            .fold(f64::MIN, f64::max);
        let bottom = placed
            .iter()
            .map(|(_, at, _)| at[1] + at[3])
            .fold(f64::MIN, f64::max);
        Ok((placed, [left, top, right, bottom]))
    }

    /// What of the artwork one way of putting it on a box cannot make:
    /// a mark it has no means for, which is left out of its file, and
    /// what is finer than it holds. The figures are [`least`]'s.
    pub fn art_fine(&self, process: Process) -> Vec<String> {
        let name = PROCESSES
            .iter()
            .find(|(_, known, _)| *known == process)
            .map_or("", |(name, _, _)| name);
        let [line, tall] = least(process);
        let mut found = Vec::new();
        for mark in &self.artwork.marks {
            let (id, kind) = (&mark.id, mark.mark.kind());
            if !mark.mark.suits(process) {
                found.push(format!(
                    "the {kind} `{id}` cannot be made by {name}, and is left out of its file"
                ));
                continue;
            }
            if let Some(ppi) = self.ppi(mark).filter(|ppi| *ppi < PRINT_PPI) {
                found.push(format!(
                    "the image `{id}` comes to {ppi:.0} pixels to an inch at full size: under \
                     the {PRINT_PPI:.0} a print is taken to want"
                ));
            }
            let width = match &mark.mark {
                Drawn::Line { width, .. } => Some(*width),
                Drawn::Rect { width, .. } | Drawn::Circle { width, .. } => *width,
                Drawn::Pattern { weight, .. } => Some(*weight),
                Drawn::Text {
                    height,
                    font: Some(font),
                    ..
                } if font == "deco" => Some(height * letters::WEIGHT / 1000),
                _ => None,
            };
            if let Some(width) = width.filter(|width| *width < line) {
                found.push(format!(
                    "the {kind} `{id}` is drawn {} wide: under the {} {name} is taken to hold",
                    said(width),
                    said(line)
                ));
            }
            let height = match &mark.mark {
                Drawn::Text { height, .. } => Some(*height),
                Drawn::Scale { .. } => Some(SCALE_LETTERS),
                _ => None,
            };
            if let Some(height) = height.filter(|height| *height < tall) {
                found.push(format!(
                    "the letters of `{id}` are {} high: under the {} {name} is taken to hold",
                    said(height),
                    said(tall)
                ));
            }
            if matches!(&mark.mark, Drawn::Text { font, .. } if font.as_deref() != Some("deco")) {
                let note = "words in the computer's own letters are turned to outlines by \
                            whoever prints them, or by saying `deco`"
                    .to_owned();
                if !found.contains(&note) {
                    found.push(note);
                }
            }
        }
        found
    }

    /// The panels that have artwork.
    pub fn art_panels(&self) -> Vec<&'static str> {
        let Some(shape) = &self.shape else {
            return Vec::new();
        };
        shape
            .panels()
            .iter()
            .copied()
            .filter(|panel| self.artwork.marks.iter().any(|mark| mark.panel == *panel))
            .collect()
    }

    /// A panel's artwork alone, the size of the panel, with nothing
    /// where a hole is: to lay on the solid.
    pub fn art_layer(&self, panel: &str) -> Option<String> {
        self.art_layer_of(panel, &|_| true)
    }

    /// The same of only some of a panel's marks: of its grounds, for
    /// what a word on them is read against.
    pub fn art_layer_of(&self, panel: &str, wanted: &dyn Fn(&Mark) -> bool) -> Option<String> {
        let [w, h] = self.shape.as_ref()?.panel(panel)?;
        let marks: Vec<&Mark> = self
            .artwork
            .marks
            .iter()
            .filter(|mark| mark.panel == panel && wanted(mark))
            .collect();
        if marks.is_empty() {
            return None;
        }
        // Nothing of it is where the panel is cut away.
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" \
             viewBox=\"0 0 {w} {h}\"><mask id=\"holes\" maskUnits=\"userSpaceOnUse\" x=\"0\" \
             y=\"0\" width=\"{w}\" height=\"{h}\"><rect width=\"{w}\" height=\"{h}\" \
             fill=\"#ffffff\"/>",
            w = n(w),
            h = n(h)
        );
        for opening in self.openings().iter().filter(|o| o.panel == panel) {
            let [x, y] = opening.at;
            let _ = match opening.cut {
                Some([cw, ch]) => write!(
                    svg,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#000000\"/>",
                    n(x - cw / 2),
                    n(y - ch / 2),
                    n(cw),
                    n(ch)
                ),
                None => write!(
                    svg,
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"#000000\"/>",
                    n(x),
                    n(y),
                    n(opening.drill / 2)
                ),
            };
        }
        svg.push_str("</mask><g font-family=\"sans-serif\" mask=\"url(#holes)\">");
        for mark in marks {
            svg.push_str(&self.mark_svg(mark, &self.ink_of(mark)));
        }
        svg.push_str("</g></svg>");
        Some(svg)
    }

    /// A panel as whoever designs its artwork looks at it: the box's
    /// colour, the artwork, and over it what is on the panel, each
    /// thing as the circle it covers with its name, so that what a knob
    /// hides and what it could be part of is seen. A millimetre of the
    /// panel is a millimetre of the sheet.
    pub fn art_look(&self, panel: &str) -> Option<Sheet> {
        let [w, h] = self.shape.as_ref()?.panel(panel)?;
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" \
             viewBox=\"0 0 {w} {h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"{}\"/>",
            self.colour(),
            w = n(w),
            h = n(h)
        );
        if let Some(layer) = self.art_layer(panel) {
            // The layer is a drawing of its own in the panel's own
            // millimetres: what is in it goes in as it is.
            if let (Some(opens), Some(closes)) = (layer.find('>'), layer.rfind("</svg>")) {
                svg.push_str("<g>");
                svg.push_str(&layer[opens + 1..closes]);
                svg.push_str("</g>");
            }
        }
        svg.push_str("<g font-family=\"sans-serif\">");
        for item in self.items.iter().filter(|item| item.panel == panel) {
            let reach = item.cover().max(item.drill()) / 2;
            if reach == 0 {
                continue;
            }
            let _ = write!(
                svg,
                "<circle cx=\"{x}\" cy=\"{y}\" r=\"{}\" fill=\"#16181b\" fill-opacity=\"0.6\" \
                 stroke=\"#ffffff\" stroke-width=\"0.25\"/><text x=\"{x}\" y=\"{}\" \
                 font-size=\"2.2\" text-anchor=\"middle\" fill=\"#ffffff\">{}</text>",
                n(reach),
                n(item.at[1] + 800),
                esc(&item.what),
                x = n(item.at[0]),
                y = n(item.at[1])
            );
        }
        svg.push_str("</g></svg>");
        Some(Sheet {
            name: panel.to_owned(),
            svg,
            size: [w, h],
        })
    }

    /// A panel's artwork as a file for whoever puts it on the box, at
    /// full size, in layers a printer's program shows by name.
    pub fn art_sheet(&self, panel: &str, process: Process) -> Option<Sheet> {
        let shape = self.shape.as_ref()?;
        let size @ [w, h] = shape.panel(panel)?;
        let marks: Vec<&Mark> = self
            .artwork
            .marks
            .iter()
            .filter(|mark| mark.panel == panel)
            .collect();
        if marks.is_empty() {
            return None;
        }
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" \
             viewBox=\"0 0 {w} {h}\">",
            w = n(w),
            h = n(h)
        );
        // A decal laid face down is drawn the other way round.
        let mirrored = process == Process::WaterslideMirrored;
        if mirrored {
            let _ = write!(svg, "<g transform=\"translate({} 0) scale(-1 1)\">", n(w));
        }
        let layer = |svg: &mut String, id: &str, inner: &str| {
            let _ = write!(svg, "<g id=\"{id}\" font-family=\"sans-serif\">{inner}</g>");
        };
        // What this way of making it has no means for is left out:
        // `art_fine` says which.
        let marks: Vec<&Mark> = marks
            .into_iter()
            .filter(|mark| mark.mark.suits(process))
            .collect();
        let drawn = |ink: Option<&str>| -> String {
            marks
                .iter()
                .map(|mark| self.mark_svg(mark, ink.unwrap_or(&self.ink_of(mark))))
                .collect()
        };
        match process {
            Process::Uv => {
                // The box's colour is the box's: only the ink is
                // printed, on white where the printer lays white first.
                layer(&mut svg, "white", &drawn(Some("#000000")));
                layer(&mut svg, "colour", &drawn(None));
            }
            Process::Etch => layer(&mut svg, "etch", &drawn(Some("#000000"))),
            Process::Screen => {
                // A film for each ink, in the order they are first
                // used: black where that ink goes.
                let mut inks: Vec<String> = Vec::new();
                for mark in &marks {
                    let ink = self.ink_of(mark);
                    if !inks.contains(&ink) {
                        inks.push(ink);
                    }
                }
                for (index, ink) in inks.iter().enumerate() {
                    let film: String = marks
                        .iter()
                        .filter(|mark| &self.ink_of(mark) == ink)
                        .map(|mark| self.mark_svg(mark, "#000000"))
                        .collect();
                    layer(
                        &mut svg,
                        &format!("screen-{}-{}", index + 1, ink.trim_start_matches('#')),
                        &film,
                    );
                }
            }
            Process::Waterslide | Process::WaterslideMirrored => {
                let ground = format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
                    n(-BLEED),
                    n(-BLEED),
                    n(w + 2 * BLEED),
                    n(h + 2 * BLEED),
                    self.artwork.colour.as_deref().unwrap_or("none")
                );
                layer(&mut svg, "colour", &format!("{ground}{}", drawn(None)));
                layer(
                    &mut svg,
                    "cut",
                    &format!(
                        "<rect width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#ff00ff\" \
                         stroke-width=\"0.1\"/>",
                        n(w),
                        n(h)
                    ),
                );
            }
        }
        // Where the holes are, to lay the print by: the panel's edge,
        // and each hole with a cross at its middle.
        let mut holes = format!(
            "<rect width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#00a0ff\" \
             stroke-width=\"0.1\"/>",
            n(w),
            n(h)
        );
        for opening in self.openings().iter().filter(|o| o.panel == panel) {
            let [x, y] = opening.at;
            match opening.cut {
                Some([cw, ch]) => {
                    let _ = write!(
                        holes,
                        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" \
                         stroke=\"#00a0ff\" stroke-width=\"0.1\"/>",
                        n(x - cw / 2),
                        n(y - ch / 2),
                        n(cw),
                        n(ch)
                    );
                }
                None => {
                    let _ = write!(
                        holes,
                        "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"#00a0ff\" \
                         stroke-width=\"0.1\"/>",
                        n(x),
                        n(y),
                        n(opening.drill / 2)
                    );
                }
            }
            let _ = write!(
                holes,
                "<path d=\"M{} {}H{}M{} {}V{}\" fill=\"none\" stroke=\"#00a0ff\" \
                 stroke-width=\"0.1\"/>",
                n(x - 1_500),
                n(y),
                n(x + 1_500),
                n(x),
                n(y - 1_500),
                n(y + 1_500)
            );
        }
        layer(&mut svg, "drill", &holes);
        if mirrored {
            svg.push_str("</g>");
        }
        svg.push_str("</svg>");
        Some(Sheet {
            name: panel.to_owned(),
            svg,
            size,
        })
    }

    /// A first design from what is on the panels: a scale round each
    /// control, the name the circuit gives the control over it (its
    /// reference where the circuit names none), and a title where there
    /// is room for one. A control has no range in the circuit, so a
    /// scale's ends are `SCALE_ENDS`, ours, which the operation says.
    /// Marks it made before are made again; the others stay.
    pub fn art_first(
        &self,
        circuit: &Circuit,
        title: Option<&str>,
        font: Option<&str>,
    ) -> Result<Vec<Mark>, String> {
        let shape = self.shape.as_ref().ok_or("there is no box yet")?;
        if let Some(font) = font
            && !letters::FONTS.iter().any(|(known, _)| *known == font)
        {
            return Err(format!(
                "`{font}` is no lettering; there are: {}",
                letters::FONTS.map(|(known, _)| known).join(", ")
            ));
        }
        let font = font.filter(|font| *font != "sans").map(str::to_owned);
        let mut made = Vec::new();
        let controls: Vec<&Item> = self
            .items
            .iter()
            .filter(|item| item.kind == "control" && shape.panel(&item.panel).is_some())
            .collect();
        for item in &controls {
            // As wide as its neighbours leave room for.
            let nearest = controls
                .iter()
                .filter(|other| other.panel == item.panel && other.what != item.what)
                .map(|other| {
                    let (dx, dy) = (
                        f64::from(other.at[0] - item.at[0]),
                        f64::from(other.at[1] - item.at[1]),
                    );
                    dx.hypot(dy) as i32
                })
                .min()
                .unwrap_or(i32::MAX);
            // Round the knob it has.
            let knob = item.cover();
            let radius = (knob / 2 + 1_000).min((nearest / 2 - TICK - 200).max(knob / 2));
            made.push(Mark {
                may_be_cut: false,
                id: format!("scale-{}", item.what),
                panel: item.panel.clone(),
                colour: None,
                mark: Drawn::Scale {
                    what: item.what.clone(),
                    radius,
                    ticks: 11,
                    from: Some(SCALE_ENDS[0].to_owned()),
                    to: Some(SCALE_ENDS[1].to_owned()),
                },
            });
            made.push(Mark {
                may_be_cut: false,
                id: format!("name-{}", item.what),
                panel: item.panel.clone(),
                colour: None,
                mark: Drawn::Text {
                    at: [item.at[0], item.at[1] - radius - TICK - 1_200],
                    text: circuit
                        .controls
                        .iter()
                        .find(|control| control.reference == item.what)
                        .map(|control| control.name.trim())
                        .filter(|name| !name.is_empty())
                        .unwrap_or(&item.what)
                        .to_owned(),
                    height: 2_500,
                    align: None,
                    turn: None,
                    font: font.clone(),
                },
            });
        }
        if let Some(title) = title {
            // On the panel with the most controls, or the top: in the
            // widest gap down it between the things that are on it.
            let panel = controls
                .first()
                .map_or("top", |item| item.panel.as_str())
                .to_owned();
            let [w, h] = shape
                .panel(&panel)
                .ok_or_else(|| format!("the box has no panel `{panel}`"))?;
            let mut taken: Vec<[i32; 2]> = self
                .items
                .iter()
                .filter(|item| item.panel == panel)
                .map(|item| {
                    let reach = item.cover().max(item.drill()) / 2 + 1_000;
                    [item.at[1] - reach, item.at[1] + reach]
                })
                .collect();
            taken.extend(
                made.iter()
                    .filter(|mark| mark.panel == panel)
                    .filter_map(|mark| {
                        let [_, top, _, bottom] = self.mark_bounds(mark)?;
                        Some([top, bottom])
                    }),
            );
            taken.push([-1, SAFE]);
            taken.push([h - SAFE, h + 1]);
            taken.sort_unstable();
            let mut gap = [0, 0];
            let mut reached = i32::MIN;
            for [top, bottom] in taken {
                if reached != i32::MIN && top - reached > gap[1] - gap[0] {
                    gap = [reached, top];
                }
                reached = reached.max(bottom);
            }
            let room = gap[1] - gap[0];
            // As tall as the gap and the panel's width let it be: how wide
            // it is at a height of 10 mm says how tall it may be.
            let at_ten = text_wide(title, 10_000, font.as_deref()).max(1);
            let height = (room - 2_000)
                .min((i64::from(w - 2 * SAFE - 2_000) * 10_000 / i64::from(at_ten)) as i32)
                .min(7_000);
            if height < LEAST_LETTERS {
                return Err(format!(
                    "there is no room on the {panel} for `{title}`: place it yourself as a text"
                ));
            }
            made.push(Mark {
                may_be_cut: false,
                id: "title".to_owned(),
                panel,
                colour: None,
                mark: Drawn::Text {
                    at: [w / 2, (gap[0] + gap[1]) / 2 + height * 35 / 100],
                    text: title.to_owned(),
                    height,
                    align: None,
                    turn: None,
                    font,
                },
            });
        }
        if made.is_empty() {
            return Err(
                "there is nothing to make a first design from: no control is on a panel, and \
                 no title is given"
                    .to_owned(),
            );
        }
        Ok(made)
    }
}

impl Item {
    /// How wide what covers the panel's outside round it is: a control's
    /// knob, or the nut and washer of what is held by one. Nothing for a
    /// plain hole.
    pub fn cover(&self) -> i32 {
        if let Some(outside) = self.outside() {
            return outside.size[0].max(outside.size[1]);
        }
        match self.kind.as_str() {
            "vent" | "hole" | "cutout" | "transformer" | "foot" => 0,
            // Its maker's sheet does not state what holds it: ours.
            _ => self.drill().max(self.cut().map_or(0, |[w, h]| w.max(h))) + 5_000,
        }
    }

    fn covered_by(&self) -> String {
        match self.outside() {
            Some(outside) => format!("{}'s {}", self.what, outside.what),
            None => format!("{}'s nut and washer", self.what),
        }
    }
}

/// How the artwork is put on the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Process {
    /// Printed on the box: a layer of white under a layer of colour.
    Uv,
    /// A decal or a sticker, with its cut line.
    Waterslide,
    /// A decal laid face down: drawn the other way round.
    WaterslideMirrored,
    /// Etched or engraved: one colour.
    Etch,
    /// Printed through a screen: a film for each ink.
    Screen,
}

pub const PROCESSES: [(&str, Process, &str); 5] = [
    (
        "uv",
        Process::Uv,
        "for UV printing: the layers `white` and `colour`, and `drill` to lay it by",
    ),
    (
        "waterslide",
        Process::Waterslide,
        "for a decal or a sticker: `colour` with the box's colour carried 2 mm past the edge, \
         `cut` and `drill`",
    ),
    (
        "waterslide-mirrored",
        Process::WaterslideMirrored,
        "for a decal laid face down: the same, the other way round",
    ),
    (
        "etch",
        Process::Etch,
        "for etching or engraving: `etch` in one colour, and `drill`",
    ),
    (
        "screen",
        Process::Screen,
        "for screen printing: a layer `screen-N-RRGGBB` for each ink, drawn black as a film \
         is, and `drill`",
    ),
];

pub fn process_named(name: &str) -> Result<Process, String> {
    PROCESSES
        .iter()
        .find(|(known, _, _)| *known == name)
        .map(|(_, process, _)| *process)
        .ok_or_else(|| {
            format!(
                "`{name}` is not a way to put artwork on a box; there are: {}",
                PROCESSES.map(|(known, _, _)| known).join(", ")
            )
        })
}

/// Which way a set of marks is lined up.
pub const EDGES: [&str; 6] = ["left", "centre", "right", "top", "middle", "bottom"];

impl Mark {
    /// Whether it is a picture that may be cut: said so, and of a kind
    /// that can be.
    pub fn is_cut(&self) -> bool {
        self.may_be_cut && self.mark.may_be_cut()
    }

    /// Moved by so much; a scale stays round its control.
    pub fn moved(&mut self, [dx, dy]: [i32; 2]) -> Result<(), String> {
        let by = |at: &mut [i32; 2]| {
            at[0] += dx;
            at[1] += dy;
        };
        match &mut self.mark {
            Drawn::Text { at, .. }
            | Drawn::Rect { at, .. }
            | Drawn::Circle { at, .. }
            | Drawn::Graphic { at, .. } => by(at),
            Drawn::Line { from, to, .. } => {
                by(from);
                by(to);
            }
            Drawn::Scale { what, .. } => {
                return Err(format!(
                    "the scale `{}` is round {what} and goes where it goes",
                    self.id
                ));
            }
            Drawn::Image { at: Some(at), .. } => by(at),
            Drawn::Painting { .. } => {
                return Err(format!(
                    "the painting `{}` is over its whole panel: a part of it is moved with \
                     `art_part`",
                    self.id
                ));
            }
            Drawn::Pattern { .. } | Drawn::Gradient { .. } | Drawn::Image { .. } => {
                return Err(format!(
                    "the {} `{}` is over its whole panel and has no place to move from",
                    self.mark.kind(),
                    self.id
                ));
            }
        }
        Ok(())
    }
}

impl Shape {
    /// Whether the box has such a panel, as a refusal says it.
    pub(super) fn panel_or_refuse(&self, panel: &str) -> Result<[i32; 2], String> {
        self.panel(panel).ok_or_else(|| {
            format!(
                "the box has no panel `{panel}`; it has: {}",
                self.panels().join(", ")
            )
        })
    }
}
