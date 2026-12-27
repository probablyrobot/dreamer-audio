//! A painting for a panel: free shapes, each with its own colours, in
//! named parts, read from an SVG somebody drew (`docs/enclosures.md`).
//!
//! The file is data. What is taken is the outline of each shape (a
//! path, a circle, an ellipse, a rectangle, a polygon, a line), its
//! fill, its stroke and how far it lets through, the `id` of the group
//! it is in, and where a `transform` puts it; every outline is written
//! again here as a path of whole moves, lines and curves, so nothing of
//! the file's own text is kept but colours and names that passed as
//! such. Nothing is followed: no script, style sheet, link, picture or
//! font, and what was not taken is said. No I/O.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::art::is_colour;

/// The most shapes a painting is of, and the longest its file.
pub const MOST_SHAPES: usize = 4_000;
pub const LONGEST: usize = 2_000_000;

/// One shape of a painting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    /// The part it belongs to: the `id` of the group it was drawn in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// Its outline: moves, lines, curves and closes, in the painting's
    /// own units.
    pub d: String,
    /// `#rrggbb`; not filled if not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    /// How wide its stroke is, in thousandths of the painting's units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    /// How much of what is under it it hides, in hundredths; all if not
    /// said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<u8>,
}

/// What was read of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Painted {
    /// The file's `viewBox`, in thousandths of its units.
    pub view: [i32; 4],
    pub shapes: Vec<Shape>,
    /// What of the file was not taken, to say.
    pub left: Vec<String>,
}

/// A piece of an outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Move([f64; 2]),
    Line([f64; 2]),
    Curve([f64; 2], [f64; 2], [f64; 2]),
    Close,
}

/// Where a `transform` puts a point: `[a, b, c, d, e, f]` as SVG has it.
type Placing = [f64; 6];
const AS_IT_IS: Placing = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn placed(by: &Placing, [x, y]: [f64; 2]) -> [f64; 2] {
    [by[0] * x + by[2] * y + by[4], by[1] * x + by[3] * y + by[5]]
}

/// First `inner`, then `outer`.
fn both(outer: &Placing, inner: &Placing) -> Placing {
    [
        outer[0] * inner[0] + outer[2] * inner[1],
        outer[1] * inner[0] + outer[3] * inner[1],
        outer[0] * inner[2] + outer[2] * inner[3],
        outer[1] * inner[2] + outer[3] * inner[3],
        outer[0] * inner[4] + outer[2] * inner[5] + outer[4],
        outer[1] * inner[4] + outer[3] * inner[5] + outer[5],
    ]
}

/// How much a placing makes a length larger: for a stroke's width.
fn stretch(by: &Placing) -> f64 {
    (by[0] * by[3] - by[1] * by[2]).abs().sqrt()
}

fn numbers(text: &str) -> Option<Vec<f64>> {
    text.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|word| !word.is_empty())
        .map(|word| word.parse::<f64>().ok().filter(|value| value.is_finite()))
        .collect()
}

/// A `transform` as one placing. None for one that is not written as
/// one is.
fn placing(text: &str) -> Option<Placing> {
    let mut all = AS_IT_IS;
    let mut rest = text.trim();
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let close = rest.find(')')?;
        let name = rest[..open].trim().trim_start_matches(',').trim();
        let given = numbers(rest.get(open + 1..close)?)?;
        let one: Placing = match (name, given.as_slice()) {
            ("translate", [x]) => [1.0, 0.0, 0.0, 1.0, *x, 0.0],
            ("translate", [x, y]) => [1.0, 0.0, 0.0, 1.0, *x, *y],
            ("scale", [s]) => [*s, 0.0, 0.0, *s, 0.0, 0.0],
            ("scale", [x, y]) => [*x, 0.0, 0.0, *y, 0.0, 0.0],
            ("rotate", [degrees]) => {
                let (sin, cos) = degrees.to_radians().sin_cos();
                [cos, sin, -sin, cos, 0.0, 0.0]
            }
            ("rotate", [degrees, x, y]) => {
                let (sin, cos) = degrees.to_radians().sin_cos();
                both(
                    &[1.0, 0.0, 0.0, 1.0, *x, *y],
                    &both(
                        &[cos, sin, -sin, cos, 0.0, 0.0],
                        &[1.0, 0.0, 0.0, 1.0, -x, -y],
                    ),
                )
            }
            ("skewX", [degrees]) => [1.0, 0.0, degrees.to_radians().tan(), 1.0, 0.0, 0.0],
            ("skewY", [degrees]) => [1.0, degrees.to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            ("matrix", [a, b, c, d, e, f]) => [*a, *b, *c, *d, *e, *f],
            _ => return None,
        };
        all = both(&all, &one);
        rest = rest[close + 1..].trim();
    }
    all.iter().all(|value| value.is_finite()).then_some(all)
}

/// An arc as SVG gives one, as curves.
fn arc(
    from: [f64; 2],
    radii: [f64; 2],
    turn: f64,
    large: bool,
    sweep: bool,
    to: [f64; 2],
) -> Vec<Seg> {
    let (mut rx, mut ry) = (radii[0].abs(), radii[1].abs());
    if rx < 1e-9 || ry < 1e-9 || (from[0] - to[0]).hypot(from[1] - to[1]) < 1e-12 {
        return vec![Seg::Line(to)];
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (dx, dy) = ((from[0] - to[0]) / 2.0, (from[1] - to[1]) / 2.0);
    let (x1, y1) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let grow = (x1 / rx).powi(2) + (y1 / ry).powi(2);
    if grow > 1.0 {
        rx *= grow.sqrt();
        ry *= grow.sqrt();
    }
    let under = (rx * y1).powi(2) + (ry * x1).powi(2);
    let mut k = (((rx * ry).powi(2) - under) / under).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let (cx1, cy1) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let centre = [
        cos * cx1 - sin * cy1 + (from[0] + to[0]) / 2.0,
        sin * cx1 + cos * cy1 + (from[1] + to[1]) / 2.0,
    ];
    let angle = |x: f64, y: f64| y.atan2(x);
    let begin = angle((x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut round = angle((-x1 - cx1) / rx, (-y1 - cy1) / ry) - begin;
    if sweep && round < 0.0 {
        round += std::f64::consts::TAU;
    } else if !sweep && round > 0.0 {
        round -= std::f64::consts::TAU;
    }
    let pieces = (round.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let each = round / pieces as f64;
    let handle = 4.0 / 3.0 * (each / 4.0).tan();
    let at = |a: f64| -> ([f64; 2], [f64; 2]) {
        let (s, c) = a.sin_cos();
        (
            [
                centre[0] + cos * rx * c - sin * ry * s,
                centre[1] + sin * rx * c + cos * ry * s,
            ],
            [-cos * rx * s - sin * ry * c, -sin * rx * s + cos * ry * c],
        )
    };
    let mut out = Vec::new();
    for piece in 0..pieces {
        let (a, b) = (
            begin + each * piece as f64,
            begin + each * (piece + 1) as f64,
        );
        let ((p0, d0), (p1, d1)) = (at(a), at(b));
        let end = if piece + 1 == pieces { to } else { p1 };
        out.push(Seg::Curve(
            [p0[0] + handle * d0[0], p0[1] + handle * d0[1]],
            [p1[0] - handle * d1[0], p1[1] - handle * d1[1]],
            end,
        ));
    }
    out
}

/// A path's data as whole moves, lines and curves. Why not, in words.
pub fn outline(data: &str) -> Result<Vec<Seg>, String> {
    // Letters and numbers, a number ending where the next one begins.
    let bytes = data.as_bytes();
    let mut at = 0;
    let mut words: Vec<Result<f64, char>> = Vec::new();
    while at < bytes.len() {
        let c = bytes[at] as char;
        if c.is_ascii_whitespace() || c == ',' {
            at += 1;
        } else if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            words.push(Err(c));
            at += 1;
        } else {
            let begin = at;
            let (mut dot, mut power) = (false, false);
            while at < bytes.len() {
                let c = bytes[at] as char;
                let fits = c.is_ascii_digit()
                    || (c == '.' && !dot && !power)
                    || ((c == '-' || c == '+')
                        && (at == begin || matches!(bytes[at - 1], b'e' | b'E')))
                    || ((c == 'e' || c == 'E') && !power && at > begin);
                if !fits {
                    break;
                }
                dot |= c == '.';
                power |= c == 'e' || c == 'E';
                at += 1;
            }
            let number = data[begin..at]
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite() && value.abs() < 1e7)
                .ok_or_else(|| "a path with what is no number in it".to_owned())?;
            if at == begin {
                return Err("a path with what is no number in it".to_owned());
            }
            words.push(Ok(number));
        }
    }
    let mut segs = Vec::new();
    let (mut here, mut begun) = ([0.0, 0.0], [0.0, 0.0]);
    // The handle a smooth curve mirrors.
    let mut handle: Option<([f64; 2], bool)> = None;
    let mut letter = ' ';
    let mut index = 0;
    while index < words.len() {
        if let Err(found) = words[index] {
            letter = found;
            index += 1;
            if matches!(letter, 'Z' | 'z') {
                segs.push(Seg::Close);
                here = begun;
                handle = None;
                continue;
            }
        }
        let needs = match letter.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            _ => {
                return Err(format!(
                    "a path with `{letter}` in it, which is no move of one"
                ));
            }
        };
        let mut given = [0.0; 7];
        for slot in given.iter_mut().take(needs) {
            *slot = match words.get(index) {
                Some(Ok(number)) => *number,
                _ => return Err(format!("a path whose `{letter}` lacks its numbers")),
            };
            index += 1;
        }
        let relative = letter.is_ascii_lowercase();
        let point = |x: f64, y: f64| {
            if relative {
                [here[0] + x, here[1] + y]
            } else {
                [x, y]
            }
        };
        let mut next_handle = None;
        match letter.to_ascii_uppercase() {
            'M' => {
                here = point(given[0], given[1]);
                begun = here;
                segs.push(Seg::Move(here));
                // More pairs after a move are lines.
                letter = if relative { 'l' } else { 'L' };
            }
            'L' => {
                here = point(given[0], given[1]);
                segs.push(Seg::Line(here));
            }
            'H' => {
                here = [
                    if relative {
                        here[0] + given[0]
                    } else {
                        given[0]
                    },
                    here[1],
                ];
                segs.push(Seg::Line(here));
            }
            'V' => {
                here = [
                    here[0],
                    if relative {
                        here[1] + given[0]
                    } else {
                        given[0]
                    },
                ];
                segs.push(Seg::Line(here));
            }
            'C' => {
                let (a, b, to) = (
                    point(given[0], given[1]),
                    point(given[2], given[3]),
                    point(given[4], given[5]),
                );
                segs.push(Seg::Curve(a, b, to));
                next_handle = Some((b, true));
                here = to;
            }
            'S' => {
                let a = match handle {
                    Some((last, true)) => [2.0 * here[0] - last[0], 2.0 * here[1] - last[1]],
                    _ => here,
                };
                let (b, to) = (point(given[0], given[1]), point(given[2], given[3]));
                segs.push(Seg::Curve(a, b, to));
                next_handle = Some((b, true));
                here = to;
            }
            'Q' | 'T' => {
                let (q, to) = if letter.eq_ignore_ascii_case(&'Q') {
                    (point(given[0], given[1]), point(given[2], given[3]))
                } else {
                    (
                        match handle {
                            Some((last, false)) => {
                                [2.0 * here[0] - last[0], 2.0 * here[1] - last[1]]
                            }
                            _ => here,
                        },
                        point(given[0], given[1]),
                    )
                };
                let third = |from: [f64; 2]| {
                    [
                        from[0] + 2.0 / 3.0 * (q[0] - from[0]),
                        from[1] + 2.0 / 3.0 * (q[1] - from[1]),
                    ]
                };
                segs.push(Seg::Curve(third(here), third(to), to));
                next_handle = Some((q, false));
                here = to;
            }
            _ => {
                let to = point(given[5], given[6]);
                segs.extend(arc(
                    here,
                    [given[0], given[1]],
                    given[2],
                    given[3] != 0.0,
                    given[4] != 0.0,
                    to,
                ));
                here = to;
            }
        }
        handle = next_handle;
    }
    match segs.first() {
        Some(Seg::Move(_)) => Ok(segs),
        Some(_) => Err("a path that does not begin with a move".to_owned()),
        None => Err("a path with nothing in it".to_owned()),
    }
}

/// An outline as it is written: to a hundredth of a unit.
pub fn written(segs: &[Seg]) -> String {
    fn n(value: f64) -> String {
        let hundredths = (value * 100.0).round() as i64;
        let (sign, hundredths) = (if hundredths < 0 { "-" } else { "" }, hundredths.abs());
        match (hundredths / 100, hundredths % 100) {
            (whole, 0) => format!("{sign}{whole}"),
            (whole, part) if part % 10 == 0 => format!("{sign}{whole}.{}", part / 10),
            (whole, part) => format!("{sign}{whole}.{part:02}"),
        }
    }
    let mut d = String::new();
    for seg in segs {
        let _ = match seg {
            Seg::Move(p) => write!(d, "M{} {}", n(p[0]), n(p[1])),
            Seg::Line(p) => write!(d, "L{} {}", n(p[0]), n(p[1])),
            Seg::Curve(a, b, p) => write!(
                d,
                "C{} {} {} {} {} {}",
                n(a[0]),
                n(a[1]),
                n(b[0]),
                n(b[1]),
                n(p[0]),
                n(p[1])
            ),
            Seg::Close => write!(d, "Z"),
        };
    }
    d
}

fn each_point(segs: &mut [Seg], mut with: impl FnMut(&mut [f64; 2])) {
    for seg in segs {
        match seg {
            Seg::Move(p) | Seg::Line(p) => with(p),
            Seg::Curve(a, b, p) => {
                with(a);
                with(b);
                with(p);
            }
            Seg::Close => {}
        }
    }
}

/// The box an outline lies in, by its points and its curves' handles:
/// left, top, right, bottom.
pub fn bounds(data: &str) -> Option<[f64; 4]> {
    let mut segs = outline(data).ok()?;
    let mut about = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    each_point(&mut segs, |p| {
        about = [
            about[0].min(p[0]),
            about[1].min(p[1]),
            about[2].max(p[0]),
            about[3].max(p[1]),
        ];
    });
    (about[0] <= about[2]).then_some(about)
}

/// An outline moved by so much, in its own units.
pub fn moved(data: &str, by: [f64; 2]) -> Result<String, String> {
    let mut segs = outline(data)?;
    each_point(&mut segs, |p| *p = [p[0] + by[0], p[1] + by[1]]);
    Ok(written(&segs))
}

/// A colour as a file may write it, as `#rrggbb`; `Ok(None)` for
/// `none`. The names are the sixteen of HTML.
pub fn colour(text: &str) -> Result<Option<String>, String> {
    let text = text.trim().to_ascii_lowercase();
    let named = match text.as_str() {
        "none" | "transparent" => return Ok(None),
        "black" => "#000000",
        "white" => "#ffffff",
        "red" => "#ff0000",
        "lime" => "#00ff00",
        "blue" => "#0000ff",
        "yellow" => "#ffff00",
        "aqua" | "cyan" => "#00ffff",
        "fuchsia" | "magenta" => "#ff00ff",
        "silver" => "#c0c0c0",
        "gray" | "grey" => "#808080",
        "maroon" => "#800000",
        "olive" => "#808000",
        "green" => "#008000",
        "purple" => "#800080",
        "teal" => "#008080",
        "navy" => "#000080",
        "orange" => "#ffa500",
        _ => "",
    };
    if !named.is_empty() {
        return Ok(Some(named.to_owned()));
    }
    if is_colour(&text) {
        return Ok(Some(text));
    }
    let short = text
        .strip_prefix('#')
        .filter(|rest| rest.len() == 3 && rest.bytes().all(|byte| byte.is_ascii_hexdigit()));
    match short {
        Some(rest) => Ok(Some(
            std::iter::once('#')
                .chain(rest.chars().flat_map(|c| [c, c]))
                .collect(),
        )),
        None => Err(format!(
            "a colour that is not `#rrggbb`, `#rgb`, `none` or one of the sixteen names: \
             `{}`",
            text.chars().take(24).collect::<String>()
        )),
    }
}

/// Whether a part's name is one: letters, digits, `-` and `_`.
pub fn is_part(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// How a shape is drawn where it stands in a file: what it has from the
/// groups round it.
#[derive(Debug, Clone)]
struct Standing {
    part: Option<String>,
    fill: Option<String>,
    stroke: Option<String>,
    width: f64,
    opacity: f64,
    placing: Placing,
    /// Whether it is a group at all, or something whose inside is not
    /// drawn (`defs`, a mask, a pattern).
    drawn: bool,
}

/// Reads a painting from an SVG file. Why not, in words.
pub fn read(text: &str) -> Result<Painted, String> {
    if text.len() > LONGEST {
        return Err("the file is over 2 MB: too much for a painting on a panel".to_owned());
    }
    let attribute = |tag: &str, name: &str| -> Option<String> {
        for quote in ['"', '\''] {
            let needle = format!("{name}={quote}");
            let mut from = 0;
            while let Some(found) = tag[from..].find(&needle) {
                let at = from + found;
                if tag[..at]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace)
                {
                    let rest = &tag[at + needle.len()..];
                    return rest.find(quote).map(|end| rest[..end].to_owned());
                }
                from = at + needle.len();
            }
        }
        None
    };
    // What a tag says of how it is drawn: its own attribute, or the
    // same in its `style`.
    let said = |tag: &str, name: &str| -> Option<String> {
        let styled = attribute(tag, "style").and_then(|style| {
            style.split(';').find_map(|pair| {
                let (key, value) = pair.split_once(':')?;
                (key.trim() == name).then(|| value.trim().to_owned())
            })
        });
        styled.or_else(|| attribute(tag, name))
    };
    let mut view = None;
    let mut shapes: Vec<Shape> = Vec::new();
    let mut others: Vec<String> = Vec::new();
    let mut left: Vec<String> = Vec::new();
    let mut note = |line: String| {
        if !left.contains(&line) {
            left.push(line);
        }
    };
    let mut stack = vec![Standing {
        part: None,
        fill: Some("#000000".to_owned()),
        stroke: None,
        width: 1.0,
        opacity: 1.0,
        placing: AS_IT_IS,
        drawn: true,
    }];
    for piece in text.split('<').skip(1) {
        let Some(end) = piece.find('>') else {
            continue;
        };
        let tag = &piece[..end];
        if tag.starts_with('!') || tag.starts_with('?') {
            continue;
        }
        if let Some(closed) = tag.strip_prefix('/') {
            let closed = closed.trim();
            if matches!(
                closed,
                "g" | "defs" | "mask" | "clipPath" | "pattern" | "symbol" | "marker"
            ) && stack.len() > 1
            {
                stack.pop();
            }
            continue;
        }
        let name: String = tag
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == ':' || *c == '-')
            .collect();
        if name.is_empty() {
            continue;
        }
        let closes_itself = tag.trim_end().ends_with('/');
        let above = stack.last().expect("never empty").clone();
        // How this one stands: what it says, over what is round it.
        let mut standing = above.clone();
        for (key, slot) in [
            ("fill", &mut standing.fill),
            ("stroke", &mut standing.stroke),
        ] {
            if let Some(given) = said(tag, key) {
                if given.trim().starts_with("url(") {
                    note(format!(
                        "a {key} that is a gradient or a pattern of the file's is not taken: \
                         the shape has no {key}"
                    ));
                    *slot = None;
                } else if given.trim() != "currentColor" && given.trim() != "inherit" {
                    *slot = colour(&given)?;
                }
            }
        }
        if let Some(given) = said(tag, "stroke-width") {
            standing.width = given
                .trim()
                .trim_end_matches("px")
                .parse::<f64>()
                .ok()
                .filter(|width| width.is_finite() && *width >= 0.0)
                .ok_or_else(|| format!("a stroke's width that is no number: `{given}`"))?;
        }
        for key in ["opacity", "fill-opacity"] {
            if let Some(given) = said(tag, key) {
                let one = given
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| format!("an opacity that is no number: `{given}`"))?;
                standing.opacity *= one.clamp(0.0, 1.0);
            }
        }
        if let Some(given) = attribute(tag, "transform") {
            let one = placing(&given)
                .ok_or_else(|| format!("a `transform` that is not written as one is: `{given}`"))?;
            standing.placing = both(&above.placing, &one);
        }
        let number = |key: &str| -> Result<f64, String> {
            match attribute(tag, key) {
                None => Ok(0.0),
                Some(given) => given
                    .trim()
                    .trim_end_matches("px")
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| format!("a {name} whose `{key}` is no number: `{given}`")),
            }
        };
        let round = |cx: f64, cy: f64, rx: f64, ry: f64| {
            format!(
                "M{} {}A{rx} {ry} 0 1 0 {} {cy}A{rx} {ry} 0 1 0 {} {cy}Z",
                cx - rx,
                cy,
                cx + rx,
                cx - rx
            )
        };
        let data = match name.as_str() {
            "svg" => {
                if view.is_none() {
                    let length = |key: &str| {
                        attribute(tag, key).and_then(|text| {
                            text.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%')
                                .parse::<f64>()
                                .ok()
                        })
                    };
                    view = attribute(tag, "viewBox")
                        .and_then(|text| numbers(&text))
                        .filter(|found| found.len() == 4)
                        .or_else(|| Some(vec![0.0, 0.0, length("width")?, length("height")?]));
                }
                continue;
            }
            "g" => {
                if !closes_itself {
                    if let Some(id) = attribute(tag, "id") {
                        if !is_part(&id) {
                            return Err(format!(
                                "a group's `id` is a part's name: letters, digits, `-` and `_`, \
                                 at most 40; not `{}`",
                                id.chars().take(48).collect::<String>()
                            ));
                        }
                        // The outermost name is the part's.
                        standing.part = above.part.clone().or(Some(id));
                    }
                    stack.push(standing);
                }
                continue;
            }
            "defs" | "mask" | "clipPath" | "pattern" | "symbol" | "marker" => {
                if name != "defs" {
                    note(format!("not taken: what is in a `{name}`"));
                }
                if !closes_itself {
                    standing.drawn = false;
                    stack.push(standing);
                }
                continue;
            }
            "title" | "desc" | "metadata" | "linearGradient" | "radialGradient" | "stop" => {
                continue;
            }
            _ if !above.drawn => continue,
            "path" => attribute(tag, "d").ok_or("a path with no `d`")?,
            "circle" => {
                let r = number("r")?;
                round(number("cx")?, number("cy")?, r, r)
            }
            "ellipse" => round(number("cx")?, number("cy")?, number("rx")?, number("ry")?),
            "rect" => {
                let (x, y, w, h) = (
                    number("x")?,
                    number("y")?,
                    number("width")?,
                    number("height")?,
                );
                let (mut rx, mut ry) = (number("rx")?, number("ry")?);
                if rx == 0.0 {
                    rx = ry;
                }
                if ry == 0.0 {
                    ry = rx;
                }
                let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
                if rx > 0.0 {
                    format!(
                        "M{} {y}H{}A{rx} {ry} 0 0 1 {} {}V{}A{rx} {ry} 0 0 1 {} {}H{}A{rx} {ry} \
                         0 0 1 {x} {}V{}A{rx} {ry} 0 0 1 {} {y}Z",
                        x + rx,
                        x + w - rx,
                        x + w,
                        y + ry,
                        y + h - ry,
                        x + w - rx,
                        y + h,
                        x + rx,
                        y + h - ry,
                        y + ry,
                        x + rx
                    )
                } else {
                    format!("M{x} {y}H{}V{}H{x}Z", x + w, y + h)
                }
            }
            "line" => format!(
                "M{} {}L{} {}",
                number("x1")?,
                number("y1")?,
                number("x2")?,
                number("y2")?
            ),
            "polygon" | "polyline" => {
                let points = attribute(tag, "points")
                    .and_then(|text| numbers(&text))
                    .filter(|found| found.len() >= 4 && found.len() % 2 == 0)
                    .ok_or_else(|| format!("a {name} whose `points` are not pairs of numbers"))?;
                let mut d = String::new();
                for (index, pair) in points.chunks(2).enumerate() {
                    let _ = write!(
                        d,
                        "{}{} {}",
                        if index == 0 { 'M' } else { 'L' },
                        pair[0],
                        pair[1]
                    );
                }
                if name == "polygon" {
                    d.push('Z');
                }
                d
            }
            other => {
                if !others.iter().any(|known| known == other) {
                    others.push(other.to_owned());
                }
                continue;
            }
        };
        let mut segs = outline(&data)?;
        each_point(&mut segs, |p| *p = placed(&standing.placing, *p));
        if standing.fill.is_none() && standing.stroke.is_none() {
            // Nothing of it would be seen.
            continue;
        }
        let width = (standing.width * stretch(&standing.placing) * 1000.0).round();
        shapes.push(Shape {
            part: standing.part.clone(),
            d: written(&segs),
            fill: standing.fill.clone(),
            width: standing
                .stroke
                .is_some()
                .then_some(width.clamp(0.0, 1e8) as i32),
            stroke: standing.stroke.clone(),
            opacity: (standing.opacity < 0.995).then_some((standing.opacity * 100.0).round() as u8),
        });
        if shapes.len() > MOST_SHAPES {
            return Err(format!(
                "the file has over {MOST_SHAPES} shapes: too much for a painting on a panel"
            ));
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
    if shapes.is_empty() {
        return Err(format!(
            "the file has no shape to take{}",
            if others.is_empty() {
                String::new()
            } else {
                format!(" (it has: {})", others.join(", "))
            }
        ));
    }
    if !others.is_empty() {
        left.insert(
            0,
            format!("not taken, being no shape: {}", others.join(", ")),
        );
    }
    Ok(Painted {
        view: [0, 1, 2, 3].map(|index| (view[index] * 1000.0).round() as i32),
        shapes,
        left,
    })
}

/// Why a shape is not one as it is kept, if it is not.
pub fn shape_problem(shape: &Shape) -> Option<String> {
    if shape.d.len() > 200_000 || outline(&shape.d).is_err() {
        return Some("a shape's outline is not one".to_owned());
    }
    if let Some(part) = &shape.part
        && !is_part(part)
    {
        return Some(format!("`{part}` is not a part's name"));
    }
    for colour in [&shape.fill, &shape.stroke].into_iter().flatten() {
        if !is_colour(colour) {
            return Some(format!(
                "a shape's colour is written as `#rrggbb`: not `{colour}`"
            ));
        }
    }
    if shape
        .width
        .is_some_and(|width| !(0..=100_000_000).contains(&width))
        || shape.opacity.is_some_and(|opacity| opacity > 100)
    {
        return Some("a shape's stroke or opacity is out of range".to_owned());
    }
    None
}

/// A shape as SVG, in the painting's own units.
pub fn shape_svg(shape: &Shape) -> String {
    let mut svg = format!(
        "<path d=\"{}\" fill=\"{}\"",
        shape.d,
        shape.fill.as_deref().unwrap_or("none")
    );
    if let Some(stroke) = &shape.stroke {
        let width = f64::from(shape.width.unwrap_or(1000)) / 1000.0;
        let _ = write!(
            svg,
            " stroke=\"{stroke}\" stroke-width=\"{width}\" stroke-linejoin=\"round\" \
             stroke-linecap=\"round\""
        );
    }
    // Of its fill and of its stroke each, so that no renderer has to
    // draw the shape aside first: one shape, not a group.
    if let Some(opacity) = shape.opacity {
        let part = f64::from(opacity) / 100.0;
        let _ = write!(svg, " fill-opacity=\"{part}\"");
        if shape.stroke.is_some() {
            let _ = write!(svg, " stroke-opacity=\"{part}\"");
        }
    }
    svg.push_str("/>");
    svg
}

/// The families of colour a painting is measured in: a rule of ours,
/// by a colour's hue, how strong it is and how light.
pub const FAMILIES: [&str; 11] = [
    "red", "orange", "yellow", "green", "cyan", "blue", "purple", "pink", "black", "white", "grey",
];

/// The family a colour is of: black under a fifth of full light; white
/// or grey where it has under a sixth of full colour; else by its hue,
/// red being the 30 degrees round 0.
pub fn family([r, g, b]: [u8; 3]) -> &'static str {
    let (r, g, b) = (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    );
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    if most < 0.2 {
        return "black";
    }
    let strength = (most - least) / most;
    if strength < 1.0 / 6.0 {
        return if most > 0.8 { "white" } else { "grey" };
    }
    let span = most - least;
    let hue = 60.0
        * if most == r {
            ((g - b) / span).rem_euclid(6.0)
        } else if most == g {
            (b - r) / span + 2.0
        } else {
            (r - g) / span + 4.0
        };
    match hue {
        h if !(15.0..345.0).contains(&h) => "red",
        h if h < 45.0 => "orange",
        h if h < 70.0 => "yellow",
        h if h < 165.0 => "green",
        h if h < 200.0 => "cyan",
        h if h < 260.0 => "blue",
        h if h < 300.0 => "purple",
        _ => "pink",
    }
}

/// Bytes as base64, for a picture written into a drawing.
pub fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = u32::from(chunk[0]) << 16
            | u32::from(*chunk.get(1).unwrap_or(&0)) << 8
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(SIGNS[(word >> (18 - 6 * index) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// What kind of picture bytes are and how many pixels across and down,
/// read from their head alone: a PNG or a JPEG, and nothing else.
pub fn picture_of(bytes: &[u8]) -> Result<(&'static str, [u32; 2]), String> {
    let word = |at: usize| -> Option<u32> {
        Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
    };
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16) == Some(b"IHDR") {
        if let (Some(w), Some(h)) = (word(16), word(20))
            && w > 0
            && h > 0
        {
            return Ok(("png", [w, h]));
        }
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        // The frame's header says the size; the pieces before it say
        // their own length.
        let mut at = 2;
        while let (Some(&0xff), Some(&kind)) = (bytes.get(at), bytes.get(at + 1)) {
            let length = usize::from(u16::from_be_bytes([
                *bytes.get(at + 2).unwrap_or(&0),
                *bytes.get(at + 3).unwrap_or(&0),
            ]));
            if matches!(kind, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
                let side = |from: usize| {
                    Some(u32::from(u16::from_be_bytes([
                        *bytes.get(from)?,
                        *bytes.get(from + 1)?,
                    ])))
                };
                if let (Some(h), Some(w)) = (side(at + 5), side(at + 7))
                    && w > 0
                    && h > 0
                {
                    return Ok(("jpg", [w, h]));
                }
                break;
            }
            if length < 2 {
                break;
            }
            at += 2 + length;
        }
    }
    Err("the file is not a PNG or a JPEG picture as one begins".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_is_written_as_whole_moves_lines_and_curves() {
        assert_eq!(
            written(&outline("m10 10 h5 v5 l-5,0 z").unwrap()),
            "M10 10L15 10L15 15L10 15Z"
        );
        assert_eq!(
            written(&outline("M0 0 Q10 0 10 10 T20 20").unwrap()),
            "M0 0C6.67 0 10 3.33 10 10C10 16.67 13.33 20 20 20"
        );
        // Numbers that run together as a drawing program writes them.
        assert_eq!(written(&outline("M1.5.5-2-3").unwrap()), "M1.5 0.5L-2 -3");
        // A half circle of radius 10 passes through its top.
        let half = outline("M0 0A10 10 0 0 1 20 0").unwrap();
        assert_eq!(half.len(), 3);
        let Seg::Curve(_, _, top) = half[1] else {
            panic!()
        };
        assert!(
            (top[0] - 10.0).abs() < 1e-9 && (top[1] + 10.0).abs() < 1e-9,
            "{top:?}"
        );
        for bad in ["", "L1 1", "M1", "M0 0 X1", "M0 0 L1e99 0"] {
            assert!(outline(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_file_gives_shapes_with_their_colours_parts_and_places() {
        let read = read(
            "<svg viewBox='0 0 100 200'><script>alert(1)</script>\
             <g id='head' fill='#f00' transform='translate(10 20)'>\
             <circle cx='0' cy='0' r='5'/>\
             <g id='eye' transform='scale(2)'><rect x='1' y='1' width='2' height='3' \
             style='fill:blue;stroke:#000;stroke-width:0.5'/></g></g>\
             <path d='M0 0L5 5' stroke='white' fill='none' opacity='0.5'/>\
             <image href='http://example.org/x.png'/><text>hi</text></svg>",
        )
        .unwrap();
        assert_eq!(read.view, [0, 0, 100_000, 200_000]);
        assert_eq!(read.shapes.len(), 3);
        let circle = &read.shapes[0];
        assert_eq!(circle.part.as_deref(), Some("head"));
        assert_eq!(circle.fill.as_deref(), Some("#ff0000"));
        assert_eq!(bounds(&circle.d).unwrap(), [5.0, 15.0, 15.0, 25.0]);
        // A group in a part is of that part, and both placings hold.
        let rect = &read.shapes[1];
        assert_eq!(rect.part.as_deref(), Some("head"));
        assert_eq!(rect.d, "M12 22L16 22L16 28L12 28Z");
        assert_eq!(
            (rect.fill.as_deref(), rect.stroke.as_deref(), rect.width),
            (Some("#0000ff"), Some("#000000"), Some(1000))
        );
        let line = &read.shapes[2];
        assert_eq!((line.part.as_deref(), line.fill.as_deref()), (None, None));
        assert_eq!(
            (line.stroke.as_deref(), line.opacity),
            (Some("#ffffff"), Some(50))
        );
        assert_eq!(
            read.left,
            ["not taken, being no shape: script, image, text"]
        );
        // Nothing of a file's own text reaches what is drawn but what
        // passed as a colour or a name.
        for shape in &read.shapes {
            assert_eq!(shape_problem(shape), None);
            assert!(!shape_svg(shape).contains("example"));
        }
        // A fill that points somewhere is not followed: the shape has
        // its stroke only, and that is said.
        let pointed =
            super::read("<svg viewBox='0 0 1 1'><circle r='1' fill='url(#g)' stroke='red'/></svg>")
                .unwrap();
        assert_eq!(pointed.shapes[0].fill, None);
        assert_eq!(
            pointed.left,
            [
                "a fill that is a gradient or a pattern of the file's is not taken: the shape has \
              no fill"
            ]
        );
        for (bad, why) in [
            (
                "<svg viewBox='0 0 1 1'><text>x</text></svg>",
                "the file has no shape to take (it has: text)",
            ),
            (
                "<svg><circle r='1'/></svg>",
                "the file has no `viewBox` and no width and height: not an SVG to read",
            ),
            (
                "<svg viewBox='0 0 1 1'><circle r='1' fill='expression(1)'/></svg>",
                "a colour that is not `#rrggbb`, `#rgb`, `none` or one of the sixteen names: `expression(1)`",
            ),
            (
                "<svg viewBox='0 0 1 1'><g id='a b'><circle r='1'/></g></svg>",
                "a group's `id` is a part's name: letters, digits, `-` and `_`, at most 40; not `a b`",
            ),
            (
                "<svg viewBox='0 0 1 1'><circle r='1' transform='spin(3)'/></svg>",
                "a `transform` that is not written as one is: `spin(3)`",
            ),
        ] {
            assert_eq!(super::read(bad).unwrap_err(), why, "{bad}");
        }
    }

    #[test]
    fn a_colour_has_a_family_and_bytes_a_kind() {
        for (colour, name) in [
            ([200, 20, 30], "red"),
            ([230, 30, 60], "red"),
            ([240, 130, 20], "orange"),
            ([240, 220, 40], "yellow"),
            ([30, 160, 60], "green"),
            ([20, 180, 200], "cyan"),
            ([30, 60, 200], "blue"),
            ([120, 40, 190], "purple"),
            ([230, 60, 170], "pink"),
            ([20, 10, 10], "black"),
            ([250, 245, 240], "white"),
            ([120, 120, 125], "grey"),
        ] {
            assert_eq!(family(colour), name, "{colour:?}");
            assert!(FAMILIES.contains(&name));
        }
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 2, 0, 0, 0, 1, 0]);
        assert_eq!(picture_of(&png).unwrap(), ("png", [512, 256]));
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 100, 0, 200, 3,
        ];
        assert_eq!(picture_of(&jpeg).unwrap(), ("jpg", [200, 100]));
        assert!(picture_of(b"GIF89a").is_err());
        assert!(picture_of(b"<svg/>").is_err());
    }
}
#[cfg(test)]
mod way_in {
    use super::read;

    /// A drawing is data: nothing in it is followed or run, an entity is
    /// not opened, and what is no shape is said by name.
    #[test]
    fn nothing_of_a_drawing_is_followed_and_what_is_wrong_is_refused() {
        let taken = read(
            r##"<svg viewBox="0 0 10 10"><script>alert(1)</script>
            <image href="http://example.invalid/y.png" width="5" height="5"/>
            <use href="other.svg#a"/><style>@import url(http://example.invalid)</style>
            <foreignObject><p>x</p></foreignObject><text>hi</text>
            <path d="M0 0L1 1Z" fill="url(#g)" onclick="x()"/>
            <rect width="5" height="5" fill="red"/></svg>"##,
        )
        .unwrap();
        // Only the rectangle: nothing came of the script, the picture,
        // the reference, the style sheet or the handler.
        assert_eq!(taken.shapes.len(), 1);
        assert_eq!(taken.shapes[0].d, "M0 0L5 0L5 5L0 5Z");
        assert_eq!(taken.shapes[0].fill.as_deref(), Some("#ff0000"));
        assert_eq!(
            taken.left,
            [
                "not taken, being no shape: script, image, use, style, foreignObject, p, text",
                "a fill that is a gradient or a pattern of the file's is not taken: the shape \
                 has no fill",
            ]
        );
        // What stands in `defs` is not drawn, and a style and a
        // transform of a shape are.
        let taken = read(
            r##"<svg viewBox="0 0 10 10"><defs><rect id="r" width="5" height="5"/></defs>
            <rect x="1" width="5" height="5" style="fill:#0f0;stroke:#000;stroke-width:0.5"
              transform="translate(2 3)"/></svg>"##,
        )
        .unwrap();
        assert_eq!(taken.shapes.len(), 1);
        assert_eq!(taken.shapes[0].d, "M3 3L8 3L8 8L3 8Z");
        assert_eq!(taken.shapes[0].width, Some(500));
        assert!(taken.left.is_empty());

        for (text, why) in [
            // An entity is not opened: what stands for a path is none.
            (
                r##"<!DOCTYPE svg [<!ENTITY a "M0 0L9 9Z">]><svg viewBox="0 0 10 10"><path d="&a;" fill="#f00"/></svg>"##,
                "a path with what is no number in it",
            ),
            (
                r##"<svg viewBox="0 0 10 10"><g id="bad name"><rect width="5" height="5"/></g></svg>"##,
                "a group's `id` is a part's name: letters, digits, `-` and `_`, at most 40; not \
                 `bad name`",
            ),
            (
                r##"<svg viewBox="0 0 10 10"><text>only</text></svg>"##,
                "the file has no shape to take (it has: text)",
            ),
            (
                r##"<svg><rect width="5" height="5"/></svg>"##,
                "the file has no `viewBox` and no width and height: not an SVG to read",
            ),
            (
                r##"<svg viewBox="0 0 10 10"><path d="M0 0 L 1" fill="#f00"/></svg>"##,
                "a path whose `L` lacks its numbers",
            ),
            (
                r##"<svg viewBox="0 0 10 10"><rect width="5" height="5" fill="chartreuse-ish"/></svg>"##,
                "a colour that is not `#rrggbb`, `#rgb`, `none` or one of the sixteen names: \
                 `chartreuse-ish`",
            ),
        ] {
            assert_eq!(read(text).unwrap_err(), why, "{text}");
        }
        let long = format!(
            r##"<svg viewBox="0 0 10 10">{}</svg>"##,
            r##"<rect width="5" height="5"/>"##.repeat(super::MOST_SHAPES + 1)
        );
        assert_eq!(
            read(&long).unwrap_err(),
            "the file has over 4000 shapes: too much for a painting on a panel"
        );
        assert_eq!(
            read(&" ".repeat(super::LONGEST + 1)).unwrap_err(),
            "the file is over 2 MB: too much for a painting on a panel"
        );
    }
}
