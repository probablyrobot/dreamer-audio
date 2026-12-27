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

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::draw::Sheet;
use super::{Enclosure, Item, Shape, said};

/// How far a potentiometer turns from one end to the other, in degrees.
pub const SWEEP: i32 = 300;
/// The knob a control is taken to wear, across: nobody's drawing, and
/// said as that wherever it matters. An item that says its `body` says
/// how wide it is behind the panel, not this.
pub const KNOB: i32 = 15_000;
/// How near the edge of its panel a mark may come.
pub const SAFE: i32 = 1_500;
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
}

impl Artwork {
    pub fn is_empty(&self) -> bool {
        self.colour.is_none() && self.ink.is_none() && self.marks.is_empty()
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
}

impl Drawn {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Scale { .. } => "scale",
            Self::Line { .. } => "line",
            Self::Rect { .. } => "rect",
            Self::Circle { .. } => "circle",
            Self::Graphic { .. } => "graphic",
        }
    }
}

/// How long a scale's ticks are, and its letters high.
const TICK: i32 = 1_000;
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
    text.replace('&', "&amp;")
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
            } => {
                let wide = i32::try_from(text.chars().count()).unwrap_or(60) * height * 6 / 10;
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
        })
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
    fn scale_letters(&self, mark: &Mark) -> Vec<[i32; 4]> {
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

    /// A mark as SVG, in millimetres on its panel, in one colour.
    pub fn mark_svg(&self, mark: &Mark, ink: &str) -> String {
        let mut svg = String::new();
        match &mark.mark {
            Drawn::Text {
                at,
                text,
                height,
                align,
                turn,
            } => {
                let anchor = match align.as_deref() {
                    Some("left") => "start",
                    Some("right") => "end",
                    _ => "middle",
                };
                let turned = turn
                    .filter(|turn| turn % 360 != 0)
                    .map_or_else(String::new, |turn| {
                        format!(" transform=\"rotate({turn} {} {})\"", n(at[0]), n(at[1]))
                    });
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
                for step in 0..*ticks {
                    // The ends and the middle are longer.
                    let long =
                        step == 0 || step + 1 == *ticks || (ticks % 2 == 1 && step == ticks / 2);
                    let reach = radius + if long { TICK } else { TICK * 6 / 10 };
                    let (a, b) = (at(step, *radius), at(step, reach));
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
                } => {
                    place(at)
                        && words(text)
                        && (100..=100_000).contains(height)
                        && align
                            .as_deref()
                            .is_none_or(|align| matches!(align, "left" | "middle" | "right"))
                        && turn.is_none_or(|turn| (-360..=360).contains(&turn))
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
                found.push(format!(
                    "the mark `{id}` is not a {} as one is written",
                    mark.mark.kind()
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
            let Some([left, top, right, bottom]) = self.mark_bounds(mark) else {
                if let Drawn::Scale { what, .. } = &mark.mark {
                    faults.push(format!(
                        "the scale `{id}` is round {what}, and {what} is not on the {}",
                        mark.panel
                    ));
                }
                continue;
            };
            if left < SAFE || top < SAFE || right > w - SAFE || bottom > h - SAFE {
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
            for item in self.items.iter().filter(|item| item.panel == mark.panel) {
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
            if contrast(&ink, &ground) < 2.5 {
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
        let [w, h] = self.shape.as_ref()?.panel(panel)?;
        let marks: Vec<&Mark> = self
            .artwork
            .marks
            .iter()
            .filter(|mark| mark.panel == panel)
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
    /// control with 0 and 10 at its ends, its name over it, and a title
    /// where there is room for one. Marks it made before are made again;
    /// the others stay.
    pub fn art_first(&self, title: Option<&str>) -> Result<Vec<Mark>, String> {
        let shape = self.shape.as_ref().ok_or("there is no box yet")?;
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
                id: format!("scale-{}", item.what),
                panel: item.panel.clone(),
                colour: None,
                mark: Drawn::Scale {
                    what: item.what.clone(),
                    radius,
                    ticks: 11,
                    from: Some("0".to_owned()),
                    to: Some("10".to_owned()),
                },
            });
            made.push(Mark {
                id: format!("name-{}", item.what),
                panel: item.panel.clone(),
                colour: None,
                mark: Drawn::Text {
                    at: [item.at[0], item.at[1] - radius - TICK - 1_200],
                    text: item.what.clone(),
                    height: 2_500,
                    align: None,
                    turn: None,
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
            let letters = i32::try_from(title.chars().count()).unwrap_or(60).max(1);
            // As tall as the gap and the panel's width let it be.
            let height = (room - 2_000)
                .min((w - 2 * SAFE - 2_000) * 10 / (letters * 6))
                .min(7_000);
            if height < LEAST_LETTERS {
                return Err(format!(
                    "there is no room on the {panel} for `{title}`: place it yourself as a text"
                ));
            }
            made.push(Mark {
                id: "title".to_owned(),
                panel,
                colour: None,
                mark: Drawn::Text {
                    at: [w / 2, (gap[0] + gap[1]) / 2 + height * 35 / 100],
                    text: title.to_owned(),
                    height,
                    align: None,
                    turn: None,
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
}

pub const PROCESSES: [(&str, Process, &str); 4] = [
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
