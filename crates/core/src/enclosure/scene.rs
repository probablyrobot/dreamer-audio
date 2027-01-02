//! An enclosure as keyed pieces of SVG, in millimetres, with what there
//! is to say of each: what the circuit pane shows of a box, and what a
//! picture of it is made of. No I/O.
//!
//! Two looks. Flat: each panel as it is seen from outside, side by side.
//! Solid: the box from in front and above, turned about its upright by
//! whole degrees; the panels that face away are not drawn. Both are the
//! same pieces, each panel's drawn in the panel's own millimetres and
//! put in its place by one transform, so a hole is where its panel has
//! it in either.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use super::{Enclosure, Opening, Shape, wanted};
use crate::board::said;
use crate::circuit::{Circuit, split_reference};
use crate::parts::Part;
use crate::scene::{Item, Palette, Picture, TitleBlock, esc, on_sheet, style_in};
use crate::symbol::n;

/// How the pieces are styled. The colours are custom properties with
/// dark defaults, as the circuit's are.
pub const STYLE: &str = concat!(
    "\
.box{color:var(--ink,#dde3e9)}\
.box text{fill:currentColor;stroke:none;font-size:2.6px;\
font-family:ui-monospace,Menlo,Consolas,'DejaVu Sans Mono','Liberation Mono',monospace}\
.box.panel .face{fill:var(--line,#303843);fill-opacity:0.35;stroke:currentColor;\
stroke-width:0.3;stroke-linejoin:round}\
.box.panel .name{fill:var(--faint,#8b97a5)}\
.box.item .hole{fill:var(--paper,#11151a);stroke:currentColor;stroke-width:0.25}\
.box.panel .screw{fill:none;stroke:currentColor;stroke-width:0.25}\
.box.item .body{fill:none;stroke:var(--faint,#8b97a5);stroke-width:0.15;\
stroke-dasharray:0.8 0.6}\
.box.item .hit{fill:transparent;stroke:none}\
.box.item .what{text-anchor:middle;font-size:2.2px}\
.box.legend text{text-anchor:middle;fill:var(--faint,#8b97a5)}\
.heat.box .glow{fill:currentColor;fill-opacity:0.16;stroke:currentColor;stroke-width:0.5}\
.heat.box .said{text-anchor:middle;fill:currentColor;font-weight:700;paint-order:stroke;\
stroke:var(--paper,#11151a);stroke-width:0.5px}\
.heat.box .air,.heat.box .head{text-anchor:start;fill:var(--ink,#e6ebf0)}\
.heat.box .head{fill:var(--faint,#8b97a5)}\
.heat.box .inside{fill:none;stroke:var(--faint,#8b97a5);stroke-width:0.25;stroke-dasharray:1.2 0.8}\
.heat.box .spot{fill:currentColor;fill-opacity:0.35}\
.heat.box .where{text-anchor:start;fill:currentColor;paint-order:stroke;\
stroke:var(--paper,#11151a);stroke-width:0.4px}",
    crate::mark::heat_style!(
        "box", thin "0.3", thick "0.6", hair "0.2", dashes "1 0.8", stale "0.5 0.7"
    )
);

/// How far the box is tipped towards the eye in the solid look, in
/// degrees.
const TIP: f64 = 30.0;
/// Between two panels laid flat, in millimetres.
const GAP: f64 = 14.0;

/// How an enclosure is looked at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seen {
    /// As a box, and not as its panels laid flat.
    pub solid: bool,
    /// How far the box is turned about its upright, in degrees, seen
    /// from above against the clock: at 0 its front faces the eye, at 90
    /// its left side.
    pub turn: i32,
}

/// An enclosure as pieces, with what there is to say of each.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Drawing {
    /// Everything, with a margin: left, top, right, bottom.
    pub bounds: [f64; 4],
    /// In drawing order: the panels, what goes through them, the words.
    pub items: Vec<Item>,
    /// What there is to say of a piece, by its key: rows of a word and
    /// what it is, lengths already in millimetres.
    pub about: BTreeMap<String, Vec<[String; 2]>>,
    /// Which piece each component of the circuit is: `RV1a` is in
    /// `part:RV1`.
    pub of: BTreeMap<String, String>,
    pub solid: bool,
    /// The turn it is seen at, from 0 to 359.
    pub turn: i32,
}

impl Drawing {
    pub fn item(&self, key: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.key == key)
    }
}

/// Where a panel's own millimetres go on the drawing: `x' = a x + c y +
/// e`, `y' = b x + d y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place([f64; 6]);

impl Place {
    fn at(self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [a, b, c, d, e, f] = self.0;
        [a * x + c * y + e, b * x + d * y + f]
    }

    fn matrix(self) -> String {
        let [a, b, c, d, e, f] = self.0;
        // Finer than a place: a turn's sine is not a round number.
        let fine = |value: f64| {
            let text = format!("{value:.5}");
            let text = text.trim_end_matches('0').trim_end_matches('.');
            if text == "-0" {
                "0".to_owned()
            } else {
                text.to_owned()
            }
        };
        format!(
            "matrix({} {} {} {} {} {})",
            fine(a),
            fine(b),
            fine(c),
            fine(d),
            fine(e),
            fine(f)
        )
    }

    /// The box about a rectangle of the panel.
    fn about(self, [l, t, r, b]: [f64; 4]) -> [f64; 4] {
        let corners = [[l, t], [r, t], [r, b], [l, b]].map(|corner| self.at(corner));
        [
            corners.iter().map(|c| c[0]).fold(f64::INFINITY, f64::min),
            corners.iter().map(|c| c[1]).fold(f64::INFINITY, f64::min),
            corners
                .iter()
                .map(|c| c[0])
                .fold(f64::NEG_INFINITY, f64::max),
            corners
                .iter()
                .map(|c| c[1])
                .fold(f64::NEG_INFINITY, f64::max),
        ]
    }
}

/// A panel that is drawn: its name, its size and where it goes.
struct Face {
    name: &'static str,
    size: [f64; 2],
    place: Place,
}

fn mm(length: i32) -> f64 {
    f64::from(length) / 1000.0
}

/// A point of a panel, as it is seen from outside, in the box's own
/// space: across from its left, back from its front, up from its
/// bottom.
fn in_box(panel: &str, [u, v]: [f64; 2], [w, d, h]: [f64; 3]) -> [f64; 3] {
    match panel {
        // Seen from above, its back edge up.
        "top" => [u, d - v, h],
        // Seen from below, its back edge up: left and right change over.
        "bottom" => [w - u, d - v, 0.0],
        "front" => [u, 0.0, h - v],
        // Seen from behind.
        "back" => [w - u, d, h - v],
        // Seen from its side, the back on the left.
        "left" => [0.0, d - u, h - v],
        _ => [w, u, h - v],
    }
}

/// The panels that are drawn, each with its place.
fn faces(shape: &Shape, seen: Seen) -> Vec<Face> {
    let Some(size) = shape.size() else {
        return Vec::new();
    };
    let whole = size.map(mm);
    let panels = shape.panels();
    let sized = |name: &'static str| {
        shape
            .panel(name)
            .map(|[width, height]| (name, [mm(width), mm(height)]))
    };
    if !seen.solid {
        // Two columns: the top beside the bottom, the front beside the
        // back, the left side beside the right.
        let rows = [["top", "bottom"], ["front", "back"], ["left", "right"]];
        let first = rows
            .iter()
            .filter(|row| panels.contains(&row[0]))
            .filter_map(|row| sized(row[0]))
            .map(|(_, [width, _])| width)
            .fold(0.0, f64::max);
        let mut found = Vec::new();
        let mut down = 0.0;
        for row in rows {
            let mut tall: f64 = 0.0;
            for (column, name) in row.into_iter().enumerate() {
                if !panels.contains(&name) {
                    continue;
                }
                let Some((name, size)) = sized(name) else {
                    continue;
                };
                let across = if column == 0 { 0.0 } else { first + GAP };
                found.push(Face {
                    name,
                    size,
                    place: Place([1.0, 0.0, 0.0, 1.0, across, down]),
                });
                tall = tall.max(size[1]);
            }
            if tall > 0.0 {
                down += tall + GAP;
            }
        }
        return found;
    }
    let turn = f64::from(seen.turn).to_radians();
    let (sine, cosine) = turn.sin_cos();
    let (tip_sine, tip_cosine) = TIP.to_radians().sin_cos();
    // The box turned about the middle of its floor, then seen from in
    // front and above: what is further back is higher on the sheet.
    let seen_at = |[x, y, z]: [f64; 3]| -> [f64; 2] {
        let (x, y) = (x - whole[0] / 2.0, y - whole[1] / 2.0);
        let across = x * cosine - y * sine;
        let back = x * sine + y * cosine;
        [across, -back * tip_sine - z * tip_cosine]
    };
    // A side is seen when it faces the eye: its outward direction,
    // turned, points to the front.
    let faces_eye = |name: &str| -> bool {
        let towards = match name {
            "top" => return true,
            "bottom" => return false,
            "front" => -cosine,
            "back" => cosine,
            "left" => -sine,
            _ => sine,
        };
        towards < -1e-9
    };
    let mut found = Vec::new();
    for name in ["top", "front", "back", "left", "right"] {
        if !panels.contains(&name) || !faces_eye(name) {
            continue;
        }
        let Some((name, size)) = sized(name) else {
            continue;
        };
        let origin = seen_at(in_box(name, [0.0, 0.0], whole));
        let across = seen_at(in_box(name, [1.0, 0.0], whole));
        let down = seen_at(in_box(name, [0.0, 1.0], whole));
        found.push(Face {
            name,
            size,
            place: Place([
                across[0] - origin[0],
                across[1] - origin[1],
                down[0] - origin[0],
                down[1] - origin[1],
                origin[0],
                origin[1],
            ]),
        });
    }
    found
}

/// The key of the piece a thing through a panel is drawn as: a port's,
/// a component's, or its own.
pub fn key_of(circuit: &Circuit, what: &str) -> String {
    if circuit.ports.iter().any(|port| port.name == what) {
        return format!("port:{what}");
    }
    let device_of = |reference: &str| {
        split_reference(reference)
            .map_or(reference, |(device, _)| device)
            .to_owned()
    };
    if circuit
        .components
        .iter()
        .any(|component| device_of(&component.reference) == what)
    {
        return format!("part:{what}");
    }
    format!("item:{what}")
}

fn row(word: impl Into<String>, value: impl Into<String>) -> [String; 2] {
    [word.into(), value.into()]
}

fn join(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// A hole in its panel's millimetres, and the box about it.
fn hole(svg: &mut String, opening: &Opening) -> [f64; 4] {
    let (x, y) = (mm(opening.at[0]), mm(opening.at[1]));
    match opening.cut {
        Some([width, height]) => {
            let (width, height) = (mm(width), mm(height));
            let _ = write!(
                svg,
                "<rect class=\"hole\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
                n(x - width / 2.0),
                n(y - height / 2.0),
                n(width),
                n(height)
            );
            [
                x - width / 2.0,
                y - height / 2.0,
                x + width / 2.0,
                y + height / 2.0,
            ]
        }
        None => {
            let radius = mm(opening.drill) / 2.0;
            let _ = write!(
                svg,
                "<circle class=\"hole\" cx=\"{}\" cy=\"{}\" r=\"{}\"/>",
                n(x),
                n(y),
                n(radius)
            );
            [x - radius, y - radius, x + radius, y + radius]
        }
    }
}

/// An enclosure and what its circuit has for it, as pieces. One with no
/// shape of a known size has none.
pub fn drawing(
    enclosure: &Enclosure,
    circuit: &Circuit,
    catalogue: &[Part],
    seen: Seen,
) -> Drawing {
    let seen = Seen {
        solid: seen.solid,
        turn: seen.turn.rem_euclid(360),
    };
    let mut items = Vec::new();
    let mut about = BTreeMap::new();
    let mut of = BTreeMap::new();
    let mut all: Option<[f64; 4]> = None;
    let faces = enclosure
        .shape
        .as_ref()
        .map_or_else(Vec::new, |shape| faces(shape, seen));
    let said_of = wanted(circuit, catalogue, enclosure.is_mains(circuit));
    // Names that can be read on a pedal and on a chassis alike.
    let letters = faces
        .iter()
        .map(|face| face.size[0].max(face.size[1]) / 60.0)
        .fold(2.6, f64::max);
    for face in &faces {
        let key = format!("panel:{}", face.name);
        let whole = [0.0, 0.0, face.size[0], face.size[1]];
        let bounds = face.place.about(whole);
        // Painted, where the artwork says the box's colour.
        let painted = enclosure
            .artwork
            .colour
            .as_deref()
            .map_or_else(String::new, |colour| {
                format!(
                    "<rect width=\"{}\" height=\"{}\" fill=\"{colour}\"/>",
                    n(face.size[0]),
                    n(face.size[1])
                )
            });
        let mut svg = format!(
            "<g class=\"box panel\" data-key=\"{key}\"><g transform=\"{}\">\
             <rect class=\"face\" width=\"{}\" height=\"{}\"/>{painted}</g>",
            face.place.matrix(),
            n(face.size[0]),
            n(face.size[1])
        );
        // A cast box's lid is its bottom: the screws that hold it are
        // where the maker's drawing has them.
        let screws = if face.name == "bottom" {
            enclosure.lid_screws()
        } else {
            Vec::new()
        };
        if !screws.is_empty() {
            let _ = write!(svg, "<g transform=\"{}\">", face.place.matrix());
            for at in &screws {
                let _ = write!(
                    svg,
                    "<circle class=\"screw\" cx=\"{}\" cy=\"{}\" r=\"{}\"/>",
                    n(mm(at[0])),
                    n(mm(at[1])),
                    n(mm(enclosure.lid_hole()) / 2.0)
                );
            }
            svg.push_str("</g>");
        }
        if !seen.solid {
            let _ = write!(
                svg,
                "<text class=\"name\" x=\"{}\" y=\"{}\" style=\"font-size:{}px\">{}</text>",
                n(bounds[0]),
                n(bounds[1] - letters / 2.0),
                n(letters),
                face.name
            );
        }
        svg.push_str("</g>");
        let through = enclosure
            .items
            .iter()
            .filter(|item| item.panel == face.name)
            .count();
        let mut rows = vec![
            row(
                face.name,
                format!(
                    "{} by {}",
                    said((face.size[0] * 1000.0).round() as i32),
                    said((face.size[1] * 1000.0).round() as i32)
                ),
            ),
            row("seen", super::draw::seen(face.name)),
        ];
        if let Some(material) = &enclosure.material {
            rows.push(row(
                "of",
                match &enclosure.finish {
                    Some(finish) => format!("{material}, {finish}"),
                    None => material.clone(),
                },
            ));
        }
        rows.push(row("through it", through.to_string()));
        if let (false, Some(record)) = (screws.is_empty(), enclosure.record()) {
            rows.push(row(
                "held by",
                format!(
                    "{} screws ({}), on centres of {} by {}",
                    record.screws,
                    record.screw,
                    said(record.screw_centres[1]),
                    said(record.screw_centres[0])
                ),
            ));
        }
        about.insert(key.clone(), rows);
        all = Some(all.map_or(bounds, |all| join(all, bounds)));
        items.push(Item { key, svg, bounds });
    }
    let labels = enclosure.labels(false);
    for item in &enclosure.items {
        let Some(face) = faces.iter().find(|face| face.name == item.panel) else {
            continue;
        };
        let key = key_of(circuit, &item.what);
        let known = said_of.iter().find(|wanted| wanted.what == item.what);
        let mut inner = String::new();
        let mut held: Option<[f64; 4]> = None;
        let openings = item.openings();
        for opening in &openings {
            let one = hole(&mut inner, opening);
            held = Some(held.map_or(one, |held| join(held, one)));
        }
        // What it takes behind the panel, where that is more than its
        // hole.
        let [wide, tall] = item.footprint().map(mm);
        let (x, y) = (mm(item.at[0]), mm(item.at[1]));
        let behind = [
            x - wide / 2.0,
            y - tall / 2.0,
            x + wide / 2.0,
            y + tall / 2.0,
        ];
        let mut held = held.unwrap_or(behind);
        if item.kind == "foot" {
            // Nothing goes through the panel: it is drawn as wide as
            // it is, on the panel.
            let _ = write!(
                inner,
                "<circle class=\"body\" cx=\"{}\" cy=\"{}\" r=\"{}\"/>",
                n(x),
                n(y),
                n(wide / 2.0)
            );
        }
        if item.kind != "vent"
            && (wide > held[2] - held[0] + 0.01 || tall > held[3] - held[1] + 0.01)
        {
            let _ = write!(
                inner,
                "<rect class=\"body\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
                n(behind[0]),
                n(behind[1]),
                n(wide),
                n(tall)
            );
            held = join(held, behind);
        }
        let _ = write!(
            inner,
            "<rect class=\"hit\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
            n(held[0]),
            n(held[1]),
            n(held[2] - held[0]),
            n(held[3] - held[1])
        );
        let title = known.map_or_else(|| item.what.clone(), |known| known.said.clone());
        let bounds = face.place.about(held);
        let mut svg = format!(
            "<g class=\"box item k-{}\" data-key=\"{}\"><title>{}</title><g transform=\"{}\">{inner}</g>",
            esc(&item.kind),
            esc(&key),
            esc(&title),
            face.place.matrix()
        );
        // Its name, where the enclosure says it is clear of the rest.
        let label = labels
            .iter()
            .find(|label| label.what == item.what && label.panel == item.panel);
        if let (false, Some(label)) = (seen.solid, label) {
            let [x, y] = face.place.at([mm(label.at[0]), mm(label.at[1])]);
            let _ = write!(
                svg,
                "<text class=\"what\" x=\"{}\" y=\"{}\">{}</text>",
                n(x),
                n(y),
                esc(&label.text)
            );
        }
        svg.push_str("</g>");
        let mut rows = vec![row(item.what.clone(), item.kind.replace('_', " "))];
        if let Some(known) = known {
            rows.push(row("for", known.said.clone()));
        }
        rows.push(row("panel", item.panel.clone()));
        rows.push(row(
            "at",
            format!("{}, {}", said(item.at[0]), said(item.at[1])),
        ));
        rows.push(match openings.first() {
            Some(Opening {
                cut: Some([w, h]), ..
            }) => row("cut-out", format!("{} by {}", said(*w), said(*h))),
            Some(opening) if openings.len() > 1 => row(
                "holes",
                format!("{} of {}", openings.len(), said(opening.drill)),
            ),
            Some(opening) => row("hole", said(opening.drill)),
            None => row("hole", "none"),
        });
        rows.push(row("behind", said(item.behind())));
        about.insert(key.clone(), rows);
        if key.starts_with("part:") {
            for component in &circuit.components {
                let device = split_reference(&component.reference)
                    .map_or(component.reference.as_str(), |(device, _)| device);
                if device == item.what {
                    of.insert(component.reference.clone(), key.clone());
                }
            }
        }
        all = Some(all.map_or(bounds, |all| join(all, bounds)));
        items.push(Item { key, svg, bounds });
    }
    for (order, legend) in enclosure.legends.iter().enumerate() {
        let Some(face) = faces.iter().find(|face| face.name == legend.panel) else {
            continue;
        };
        let height = mm(legend.height.unwrap_or(3_000));
        let (x, y) = (mm(legend.at[0]), mm(legend.at[1]));
        let wide = legend.text.chars().count() as f64 * height * 0.6;
        let bounds = face
            .place
            .about([x - wide / 2.0, y - height, x + wide / 2.0, y]);
        let key = format!("legend:{order}");
        let svg = format!(
            "<g class=\"box legend\" data-key=\"{key}\"><g transform=\"{}\">\
             <text x=\"{}\" y=\"{}\" style=\"font-size:{}px\">{}</text></g></g>",
            face.place.matrix(),
            n(x),
            n(y),
            n(height),
            esc(&legend.text)
        );
        about.insert(
            key.clone(),
            vec![
                row("words", legend.text.clone()),
                row("panel", legend.panel.clone()),
                row("letters", said(legend.height.unwrap_or(3_000))),
            ],
        );
        items.push(Item { key, svg, bounds });
    }
    // The artwork, each mark a piece, in the order it is printed.
    let mut cut: Vec<String> = Vec::new();
    for mark in &enclosure.artwork.marks {
        let Some(face) = faces.iter().find(|face| face.name == mark.panel) else {
            continue;
        };
        let Some(taken) = enclosure.mark_bounds(mark) else {
            continue;
        };
        let key = format!("art:{}", mark.id);
        let ink = enclosure.ink_of(mark);
        let svg = format!(
            "<g class=\"art\" data-key=\"{key}\"><g transform=\"{}\" \
             font-family=\"sans-serif\">{}</g></g>",
            face.place.matrix(),
            enclosure.mark_svg(mark, &ink)
        );
        let mut rows = vec![
            row("artwork", mark.mark.kind().to_owned()),
            row("name", mark.id.clone()),
            row("panel", mark.panel.clone()),
            row("ink", ink),
            row(
                "takes",
                format!(
                    "{} by {}",
                    said(taken[2] - taken[0]),
                    said(taken[3] - taken[1])
                ),
            ),
        ];
        if mark.is_cut() {
            rows.push(row(
                "may be cut",
                "by the panel's edge, and lie partly under what is on the panel".to_owned(),
            ));
        }
        about.insert(key.clone(), rows);
        // What is seen of a picture that may be cut is what is on its
        // panel.
        let seen = match enclosure.shape.as_ref().and_then(|s| s.panel(&mark.panel)) {
            Some([w, h]) if mark.is_cut() => [
                taken[0].clamp(0, w),
                taken[1].clamp(0, h),
                taken[2].clamp(0, w),
                taken[3].clamp(0, h),
            ],
            _ => taken,
        };
        let bounds = face.place.about(seen.map(mm));
        if mark.is_cut() {
            // It lies under what is on its panel, as it does on the
            // box: over the panels, under everything else, such marks
            // in their own order.
            let under = items
                .iter()
                .position(|item| !item.key.starts_with("panel:") && !cut.contains(&item.key))
                .unwrap_or(items.len());
            cut.push(key.clone());
            items.insert(under, Item { key, svg, bounds });
        } else {
            items.push(Item { key, svg, bounds });
        }
    }
    let [l, t, r, b] = all.unwrap_or([0.0, 0.0, 60.0, 40.0]);
    Drawing {
        bounds: [l - 8.0, t - 10.0, r + 8.0, b + 10.0],
        items,
        about,
        of,
        solid: seen.solid,
        turn: seen.turn,
    }
}

/// The heat of the box and of what is in it, as pieces to lay over its
/// drawing, in the scale every drawing has ([`crate::mark`]):
///
/// - each panel that is drawn in the colour of its outside's share of
///   what may be touched, with that temperature on it, and the air
///   inside in words under the drawing; where the heat has no answer for
///   the box, why;
/// - a part that comes through a panel has its mark beside it there;
/// - every other part that dissipates has its mark in a column beside
///   the panels, the warmest first: they are inside, and a box is drawn
///   from outside;
/// - under them what takes heat away: each heatsink, the box and its
///   vents, with the rise it gives where that is found.
///
/// They are hidden until asked for.
pub fn heat(
    enclosure: &Enclosure,
    board: Option<&crate::board::Board>,
    thermal: &crate::thermal::Thermal,
    marks: &crate::mark::Marks,
    seen: Seen,
) -> Vec<Item> {
    use crate::mark::{band, beside, sign_of, tag, tag_size};
    let Some(shape) = &enclosure.shape else {
        return Vec::new();
    };
    let seen = Seen {
        solid: seen.solid,
        turn: seen.turn.rem_euclid(360),
    };
    let stale = if marks.stale { " stale" } else { "" };
    let was = if marks.stale { "was " } else { "" };
    let mut items = Vec::new();
    let mut all: Option<[f64; 4]> = None;
    let faces = faces(shape, seen);
    // Figures that can be read on a pedal and on a chassis alike: a
    // fortieth of the largest panel, and no smaller than the names.
    let letters = faces
        .iter()
        .map(|face| face.size[0].max(face.size[1]) / 40.0)
        .fold(3.2, f64::max);
    for face in &faces {
        let whole = [0.0, 0.0, face.size[0], face.size[1]];
        let bounds = face.place.about(whole);
        all = Some(all.map_or(bounds, |all| join(all, bounds)));
        let Some(warm) = &thermal.enclosure else {
            continue;
        };
        let share = if warm.touch > thermal.ambient {
            (warm.surface - thermal.ambient) / (warm.touch - thermal.ambient)
        } else {
            0.0
        };
        let (sign, word) = sign_of(warm.state);
        let outside = format!(
            "the outside {} at {}, of {} at most where it is touched: an estimate",
            if marks.stale { "was" } else { "is" },
            crate::heat::degrees(warm.surface),
            crate::heat::degrees(warm.touch)
        );
        let middle = face.place.at([face.size[0] / 2.0, face.size[1] / 2.0]);
        let key = format!("heat:panel:{}", face.name);
        // The box has one temperature all over: it is written on a
        // panel where it is a degree or more off the room's, and not
        // where six panels would say the room's six times.
        let told = (warm.surface - thermal.ambient).abs() >= 1.0 || warm.state != "fine";
        let svg = format!(
            "<g class=\"heat box b{} {}{stale}\" data-key=\"{key}\"><title>{}</title>\
             <g transform=\"{}\"><rect class=\"glow\" width=\"{}\" height=\"{}\"/></g>\
             <text class=\"said\" x=\"{}\" y=\"{}\" style=\"font-size:{}px\">{}</text></g>",
            band(share.max(0.0)),
            warm.state,
            esc(&outside),
            face.place.matrix(),
            n(face.size[0]),
            n(face.size[1]),
            n(middle[0]),
            n(middle[1] + letters / 3.0),
            n(letters),
            esc(if told {
                format!(
                    "{sign}{}{word}{}{was}{}",
                    if sign.is_empty() { "" } else { " " },
                    if word.is_empty() { "" } else { " " },
                    crate::heat::degrees(warm.surface)
                )
            } else {
                String::new()
            }
            .trim_start())
        );
        items.push(Item { key, svg, bounds });
    }
    let Some([left, top, right, bottom]) = all else {
        return items;
    };
    // The air inside, or why the box has no answer.
    let (state, said, about) = match (&thermal.enclosure, &thermal.no_box) {
        (Some(warm), _) => (
            warm.state,
            format!(
                "the air inside {} at {}; {} of heat ends up in the box (an estimate)",
                if marks.stale { "was" } else { "is" },
                crate::heat::degrees(warm.air),
                crate::results::eng(warm.power, "W")
            ),
            warm.about.clone(),
        ),
        (None, Some(why)) => (
            "unknown",
            format!("no heat is found for the box: {why}"),
            why.clone(),
        ),
        (None, None) => (
            "unknown",
            "no heat is found for the box".to_owned(),
            String::new(),
        ),
    };
    items.push(Item {
        key: "heat:air".to_owned(),
        svg: format!(
            "<g class=\"heat box {state}{stale}\" data-key=\"heat:air\"><title>{}</title>\
             <text class=\"air\" x=\"{}\" y=\"{}\" style=\"font-size:{}px\">{}</text></g>",
            esc(&about),
            n(left),
            n(bottom + 2.0 * letters),
            n(letters),
            esc(&said)
        ),
        bounds: [
            left,
            bottom + letters,
            right.max(left + said.chars().count() as f64 * letters * 0.6),
            bottom + 2.5 * letters,
        ],
    });

    // The parts: beside what brings them through a panel, and the rest
    // in a column.
    let size = letters * 0.75;
    let mut taken: Vec<[f64; 4]> = Vec::new();
    let mut inside = Vec::new();
    for mark in &marks.parts {
        let through = enclosure.items.iter().find_map(|item| {
            let face = faces.iter().find(|face| face.name == item.panel)?;
            (item.what == mark.reference).then(|| face.place.at([mm(item.at[0]), mm(item.at[1])]))
        });
        let Some([x, y]) = through else {
            inside.push(mark);
            continue;
        };
        let about = [
            x - 2.0 * size,
            y - 2.0 * size,
            x + 2.0 * size,
            y + 2.0 * size,
        ];
        let (at, _) = beside(about, tag_size(&mark.lines, size), size * 0.5, &taken);
        let (plate, bounds) = tag(&mark.lines, at, size);
        taken.push(bounds);
        let key = format!("heat:{}", mark.reference);
        items.push(Item {
            svg: format!(
                "<g class=\"{}\" data-key=\"{}\"><title>{}</title>{plate}</g>",
                mark.classes("box", marks.stale),
                esc(&key),
                esc(&mark.text)
            ),
            key,
            bounds,
        });
    }
    // Where the parts inside sit: the board's outline on the top, as it
    // lies under it, and each marked part on it where it is placed. The
    // board's back is towards the top, so it is seen from its back.
    if let (Some(board), Some(place), Some(face)) = (
        board,
        enclosure.board,
        faces.iter().find(|face| face.name == "top"),
    ) && let Some([board_left, board_top, board_right, board_bottom]) = board.extent()
    {
        let (wide, long) = (mm(board_right - board_left), mm(board_bottom - board_top));
        let corner = [mm(place.at[0]), mm(place.at[1])];
        let outline: Vec<String> = [[0.0, 0.0], [wide, 0.0], [wide, long], [0.0, long]]
            .iter()
            .map(|[x, y]| {
                let [x, y] = face.place.at([corner[0] + x, corner[1] + y]);
                format!("{},{}", n(x), n(y))
            })
            .collect();
        let label = face.place.at([corner[0], corner[1]]);
        items.push(Item {
            key: "heat:board".to_owned(),
            svg: format!(
                "<g class=\"heat box{stale}\" data-key=\"heat:board\">\
                 <title>the board under the top, seen through it: where the parts that are \
                 marked sit</title><polygon class=\"inside\" points=\"{}\"/>\
                 <text class=\"head\" x=\"{}\" y=\"{}\" style=\"font-size:{}px\">\
                 the board, seen through the top</text></g>",
                outline.join(" "),
                n(label[0] + size * 0.4),
                n(label[1] + size * 1.2),
                n(size * 0.8),
            ),
            bounds: face
                .place
                .about([corner[0], corner[1], corner[0] + wide, corner[1] + long]),
        });
        for mark in &inside {
            let Some(at) = board
                .placed(crate::board::Key::Part(&mark.reference))
                .and_then(|placed| placed.at)
            else {
                continue;
            };
            let on = [
                corner[0] + mm(board_right - at[0]),
                corner[1] + mm(at[1] - board_top),
            ];
            let [x, y] = face.place.at(on);
            let key = format!("heat:at:{}", mark.reference);
            items.push(Item {
                svg: format!(
                    "<g class=\"{} at\" data-key=\"{}\"><title>{}</title>\
                     <circle class=\"edge spot\" cx=\"{}\" cy=\"{}\" r=\"{}\"/>\
                     <text class=\"where\" x=\"{}\" y=\"{}\" style=\"font-size:{}px\">{}</text></g>",
                    mark.classes("box", marks.stale),
                    esc(&key),
                    esc(&mark.text),
                    n(x),
                    n(y),
                    n(size * 0.9),
                    n(x + size * 1.3),
                    n(y + size * 0.3),
                    n(size * 0.8),
                    esc(&mark.reference)
                ),
                key,
                bounds: [x - size, y - size, x + size * 4.0, y + size],
            });
        }
    }
    // The vents, at their holes: what they carry is of all of them.
    let vents = marks.away.iter().find(|away| away.what == "vents");
    let mut holes = enclosure.items.iter().filter(|item| item.kind == "vent");
    if let (Some(away), Some(item)) = (vents, holes.next())
        && let Some(face) = faces.iter().find(|face| face.name == item.panel)
    {
        let [x, y] = face.place.at([mm(item.at[0]), mm(item.at[1])]);
        let reach = item.size.map_or(4.0, |[w, h]| mm(w.max(h)) / 2.0);
        let about = [x - reach, y - reach, x + reach, y + reach];
        let mut lines = vec![format!("vents {}", away.name)];
        lines.extend(away.short.split(" · ").map(str::to_owned));
        if away.estimate {
            lines.push("an estimate of ours".to_owned());
        }
        let (at, _) = beside(about, tag_size(&lines, size), size * 0.5, &taken);
        let (plate, bounds) = tag(&lines, at, size);
        taken.push(bounds);
        items.push(Item {
            key: "heat:vents".to_owned(),
            svg: format!(
                "<g class=\"heat box {}{stale}\" data-key=\"heat:vents\">\
                 <title>{}</title>{plate}</g>",
                away.state,
                esc(&away.text)
            ),
            bounds,
        });
    }
    let shown_at_holes = items.iter().any(|item| item.key == "heat:vents");
    let column = right + 4.0 * letters;
    let mut down = top;
    let head = |items: &mut Vec<Item>, down: &mut f64, key: &str, said: &str| {
        items.push(Item {
            key: key.to_owned(),
            svg: format!(
                "<g class=\"heat box listed{stale}\" data-key=\"{key}\">\
                 <text class=\"head\" x=\"{}\" y=\"{}\" style=\"font-size:{}px\">{}</text></g>",
                n(column),
                n(*down + size),
                n(size),
                esc(said)
            ),
            bounds: [
                column,
                *down,
                column + said.chars().count() as f64 * size * 0.6,
                *down + size * 1.3,
            ],
        });
        *down += size * 1.8;
    };
    if !inside.is_empty() {
        head(
            &mut items,
            &mut down,
            "heat:inside",
            if thermal.enclosure.is_some() {
                "inside the box"
            } else {
                "the parts"
            },
        );
    }
    for mark in &inside {
        let mut lines = mark.lines.clone();
        lines[0] = format!("{} {}", mark.reference, lines[0]);
        let (plate, bounds) = tag(&lines, [column, down], size);
        down = bounds[3] + size * 0.5;
        let key = format!("heat:{}", mark.reference);
        items.push(Item {
            svg: format!(
                "<g class=\"{} listed\" data-key=\"{}\"><title>{}</title>{plate}</g>",
                mark.classes("box", marks.stale),
                esc(&key),
                esc(&mark.text)
            ),
            key,
            bounds,
        });
    }
    if !marks.away.is_empty() {
        down += size;
        head(
            &mut items,
            &mut down,
            "heat:away",
            "what takes the heat away",
        );
    }
    for away in &marks.away {
        if away.what == "vents" && shown_at_holes {
            continue;
        }
        let mut lines = vec![format!("{} {}", away.what, away.name)];
        lines.extend(away.short.split(" · ").map(str::to_owned));
        if away.estimate {
            lines.push("an estimate of ours".to_owned());
        }
        let (plate, bounds) = tag(&lines, [column, down], size);
        down = bounds[3] + size * 0.5;
        let key = format!("heat:away:{}:{}", away.what, away.name);
        items.push(Item {
            svg: format!(
                "<g class=\"heat box listed {}{stale}\" data-key=\"{}\"><title>{}</title>{plate}</g>",
                away.state,
                esc(&key),
                esc(&away.text)
            ),
            key,
            bounds,
        });
    }
    items
}

/// How an enclosure is put on a sheet.
#[derive(Debug, Clone, Copy)]
pub struct Sheet<'a> {
    pub seen: Seen,
    pub palette: Palette,
    pub title: Option<&'a TitleBlock>,
}

/// The board where it sits under the top, seen through it: its outline
/// and its size, to lay over the enclosure's drawing. None where the
/// box does not say where its board sits, where the board has no
/// outline, or where the top is not in view.
pub fn board_under(
    enclosure: &Enclosure,
    board: Option<&crate::board::Board>,
    seen: Seen,
) -> Option<Item> {
    let shape = enclosure.shape.as_ref()?;
    let place = enclosure.board?;
    let [left, top, right, bottom] = board?.extent()?;
    let seen = Seen {
        solid: seen.solid,
        turn: seen.turn.rem_euclid(360),
    };
    let faces = faces(shape, seen);
    let face = faces.iter().find(|face| face.name == "top")?;
    let (wide, long) = (mm(right - left), mm(bottom - top));
    let corner = [mm(place.at[0]), mm(place.at[1])];
    let corners: Vec<[f64; 2]> = [[0.0, 0.0], [wide, 0.0], [wide, long], [0.0, long]]
        .iter()
        .map(|[x, y]| face.place.at([corner[0] + x, corner[1] + y]))
        .collect();
    let mut bounds = [corners[0][0], corners[0][1], corners[0][0], corners[0][1]];
    for [x, y] in &corners {
        bounds = join(bounds, [*x, *y, *x, *y]);
    }
    let points: Vec<String> = corners
        .iter()
        .map(|[x, y]| format!("{},{}", n(*x), n(*y)))
        .collect();
    let size = 2.4;
    let words = format!(
        "the board, {} by {}, seen through the top",
        said(right - left).trim_end_matches(" mm"),
        said(bottom - top)
    );
    Some(Item {
        key: "board".to_owned(),
        svg: format!(
            "<g class=\"heat box\" data-key=\"board\"><title>{words}: where it sits under \
             it</title><polygon class=\"inside\" points=\"{}\"/>\
             <text class=\"head\" x=\"{}\" y=\"{}\" style=\"font-size:{}px\">{words}</text></g>",
            points.join(" "),
            n(corners[0][0] + size * 0.4),
            n(corners[0][1] + size * 1.2),
            n(size * 0.8),
        ),
        bounds,
    })
}

/// The picture of an enclosure: the pane's pieces, text for text, with
/// the colours written out, and `over` laid over them and shown. Its
/// size is in millimetres.
pub fn picture(
    enclosure: &Enclosure,
    circuit: &Circuit,
    catalogue: &[Part],
    sheet: &Sheet<'_>,
    over: &[Item],
) -> Picture {
    let drawing = drawing(enclosure, circuit, catalogue, sheet.seen);
    let mut style = STYLE.to_owned();
    if !over.is_empty() {
        style.push_str(".heat.box{display:inline}");
    }
    let mut bounds = drawing.bounds;
    for item in over {
        bounds = join(
            bounds,
            [
                item.bounds[0] - 2.0,
                item.bounds[1] - 2.0,
                item.bounds[2] + 2.0,
                item.bounds[3] + 2.0,
            ],
        );
    }
    on_sheet(
        bounds,
        &style_in(&style, &sheet.palette),
        &sheet.palette,
        sheet.title,
        drawing
            .items
            .iter()
            .chain(over)
            .map(|item| item.svg.as_str()),
    )
}
