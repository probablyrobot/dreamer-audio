//! A board as a drawing: its edge, copper, parts, holes and words, each
//! as a piece of SVG with a key, as `crate::scene` makes them of a
//! circuit. Coordinates are millimetres.
//!
//! The canvas draws these pieces and nothing of its own; a picture file
//! is the same pieces. What has no place yet is drawn beside the board,
//! in rows, so that every board can be looked at. Seen from the back,
//! everything is mirrored left to right, as the board is when turned
//! over.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use super::footprint::{Footprint, said};
use super::left::{PadAt, devices};
use super::{Board, Key, Placed, Point};
use crate::circuit::Circuit;
use crate::parts::Part;
use crate::scene::{
    Item, NOTHING, Palette, Picture, TitleBlock, esc, grown, join, on_sheet, style_in,
};
use crate::symbol::n;

/// How the pieces are styled. The colours are custom properties with dark
/// defaults, as the circuit's are.
pub const STYLE: &str = concat!(
    "\
.pcb{color:var(--ink,#dde3e9)}\
.pcb text{fill:currentColor;stroke:none;dominant-baseline:central;\
font-family:ui-monospace,Menlo,Consolas,'DejaVu Sans Mono','Liberation Mono',monospace}\
.pcb .hit{fill:transparent;stroke:none}\
.pcb.edge .shape{fill:var(--line,#303843);fill-opacity:0.35;stroke:currentColor;\
stroke-width:0.15;stroke-linejoin:round}\
.pcb .silk{fill:none;stroke:currentColor;stroke-width:0.15;stroke-linecap:round}\
.pcb .ref{font-size:1px}\
.pcb .pad{fill:var(--pad,#c9b26a)}\
.pcb .pad.long{fill:none;stroke:var(--pad,#c9b26a);stroke-linecap:round}\
.pcb .pad.free{fill-opacity:0.45;stroke-opacity:0.45}\
.pcb .drill{fill:var(--well,#11151a)}\
.pcb.copper{color:var(--copper-front,#d9634c)}\
.pcb.copper.l-inner1{color:var(--copper-inner1,#5fb36a)}\
.pcb.copper.l-inner2{color:var(--copper-inner2,#b07fd9)}\
.pcb.copper.l-inner3{color:var(--copper-inner3,#d9b84c)}\
.pcb.copper.l-inner4{color:var(--copper-inner4,#4cc4c4)}\
.pcb.copper.l-back{color:var(--copper-back,#4c8fd9)}\
.pcb.copper .track{fill:none;stroke:currentColor;stroke-opacity:0.85;\
stroke-linecap:round;stroke-linejoin:round}\
.pcb.copper .zone{fill:currentColor;fill-opacity:0.28;stroke:currentColor;\
stroke-width:0.1;stroke-linejoin:round}\
.pcb.air line{stroke:currentColor;stroke-width:0.08;stroke-opacity:0.8;stroke-linecap:round}\
.pcb.hole circle{fill:var(--well,#11151a);stroke:var(--faint,#8b97a5);stroke-width:0.1}\
.pcb.hole circle.clear{fill:none;stroke-dasharray:0.5 0.35}\
.pcb.behind .silk,.pcb.behind text{opacity:0.4}\
.pcb.unplaced .silk,.pcb.unplaced text{stroke-dasharray:0.5 0.3;color:var(--faint,#8b97a5)}\
.pcb.tray text{font-size:1.4px;fill:var(--faint,#8b97a5)}\
.pcb.copper .strip{fill:currentColor;fill-opacity:0.55}\
.pcb.copper .bore{fill:var(--well,#11151a)}\
.pcb.cut circle{fill:var(--well,#11151a);stroke:var(--faint,#8b97a5);stroke-width:0.15}\
.pcb.cut path{stroke:var(--faint,#8b97a5);stroke-width:0.2;fill:none}\
.pcb.link{color:var(--ink,#e6e9ed)}\
.pcb.link line{stroke:currentColor;stroke-width:0.45;stroke-linecap:round}\
.pcb.link circle{fill:currentColor}\
.pcb.link.behind{opacity:0.4}\
.pcb.keepout{color:var(--faint,#8b97a5)}\
.pcb.keepout rect{fill:currentColor;fill-opacity:0.12;stroke:currentColor;stroke-width:0.12;\
stroke-dasharray:0.3 0.5}\
.pcb.keepout text{font-size:1.1px}\
.pcb.tray rect{fill:none;stroke:var(--line,#303843);stroke-width:0.12;stroke-dasharray:0.8 0.6}\
.pcb.reading .volts{display:none;font-size:1.1px;fill:var(--mark,#5cc8ff);text-anchor:middle;\
paint-order:stroke;stroke:var(--paper,#11151a);stroke-width:0.35px}",
    crate::mark::heat_style!(
        "pcb", thin "0.18", thick "0.36", hair "0.12", dashes "0.6 0.5", stale "0.3 0.4"
    )
);

/// What colours a board's nets by their class when the scene is of the
/// class `classes`: the copper, the vias and the connections still to
/// make of a supply and of the ground in their colours, and a signal's
/// in the ink. It names the circuit's nets, so it is made for a circuit.
pub fn classes_style(circuit: &Circuit) -> String {
    let mut style = String::from(
        ".classes .pcb.copper,.classes .pcb.via,.classes .pcb.air{color:var(--ink,#dde3e9)}",
    );
    for net in &circuit.nets {
        let colour = match net.class.as_str() {
            "supply" => "var(--supply,#e8a23d)",
            "ground" => "var(--ground,#6fae9b)",
            _ => continue,
        };
        // A name in a quoted value: nothing of it ends the value.
        let name: String = net
            .name
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, '"' | '\\' | '<' | '>' | '&'))
            .collect();
        if name != net.name {
            continue;
        }
        let _ = write!(
            style,
            ".classes .pcb.copper[data-net=\"{name}\"],.classes .pcb.via[data-net=\"{name}\"],\
             .classes .pcb.air[data-net=\"{name}\"]{{color:{colour}}}"
        );
    }
    style
}

/// What a run at rest found, as pieces to lay over a board: each net's
/// voltage beside the first pad that is on it. The ground has none: it
/// is where the others are measured from. They are hidden until asked
/// for.
pub fn readings(
    board: &Board,
    circuit: &Circuit,
    catalogue: &[Part],
    point: &crate::results::OperatingPoint,
    seen: Seen<'_>,
) -> Vec<Item> {
    let pen = Pen { back: seen.back };
    let mut pads = board.pads(circuit, catalogue);
    pads.sort_by(|a, b| {
        crate::circuit::natural_order(&a.of, &b.of)
            .then_with(|| crate::circuit::natural_order(&a.pad, &b.pad))
    });
    let mut items = Vec::new();
    for (name, volts) in &point.nets {
        let class = circuit
            .nets
            .iter()
            .find(|net| &net.name == name)
            .map_or("signal", |net| net.class.as_str());
        if class == "ground" {
            continue;
        }
        let Some(pad) = pads.iter().find(|pad| pad.net.as_deref() == Some(name)) else {
            continue;
        };
        let at = pen.at(pad.at);
        let said = crate::results::eng(*volts, "V");
        let key = format!("reading:net:{name}");
        items.push(Item {
            svg: format!(
                "<g class=\"pcb reading\" data-key=\"{}\" data-net=\"{}\"><title>{} at rest: {}\
                 </title><text class=\"volts\" x=\"{}\" y=\"{}\">{}</text></g>",
                attr(&key),
                attr(name),
                esc(name),
                esc(&said),
                n(at[0]),
                n(at[1] - 1.4),
                esc(&said)
            ),
            key,
            bounds: [at[0] - 2.5, at[1] - 2.2, at[0] + 2.5, at[1] - 0.8],
        });
    }
    items
}

/// How a board is looked at.
#[derive(Debug, Clone, Copy, Default)]
pub struct Seen<'a> {
    /// From the back: mirrored left to right, the back's copper on top.
    pub back: bool,
    /// Only the copper of these layers; all of it when none is said.
    pub layers: Option<&'a [String]>,
}

/// A board as pieces, with what there is to say of each.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Drawing {
    /// Everything, with a margin: left, top, right, bottom.
    pub bounds: [f64; 4],
    /// In drawing order: the edge, copper from the far side to the near,
    /// parts, vias, holes, the connections still to make, words.
    pub items: Vec<Item>,
    /// What there is to say of a piece, by its key: rows of a word and
    /// what it is, lengths already in millimetres.
    pub about: BTreeMap<String, Vec<[String; 2]>>,
    /// The copper layers there are, front to back.
    pub layers: Vec<String>,
    /// Which piece each component of the circuit is in: `U1a` and `U1b`
    /// are both in `part:U1`.
    pub of: BTreeMap<String, String>,
    /// Whether it is seen from the back.
    pub back: bool,
}

impl Drawing {
    /// The item with this key.
    pub fn item(&self, key: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.key == key)
    }
}

/// The key of the piece a thing on the board is drawn as.
pub fn key_of(key: Key<'_>) -> String {
    match key {
        Key::Part(reference) => format!("part:{reference}"),
        Key::Port(name) => format!("port:{name}"),
        Key::Pad(name) => format!("pad:{name}"),
    }
}

/// Millimetres across and down, mirrored when seen from the back.
#[derive(Clone, Copy)]
struct Pen {
    back: bool,
}

impl Pen {
    fn at(self, point: Point) -> [f64; 2] {
        let x = f64::from(point[0]) / 1000.0;
        [if self.back { -x } else { x }, f64::from(point[1]) / 1000.0]
    }
}

fn mm(length: i32) -> f64 {
    f64::from(length) / 1000.0
}

/// A box that grows to hold what is drawn.
struct Held([f64; 4]);

impl Held {
    fn new() -> Self {
        Self(NOTHING)
    }

    fn add(&mut self, at: [f64; 2], around: f64) {
        self.0 = join(
            self.0,
            [
                at[0] - around,
                at[1] - around,
                at[0] + around,
                at[1] + around,
            ],
        );
    }

    fn bounds(&self, otherwise: [f64; 2]) -> [f64; 4] {
        if self.0 == NOTHING {
            [otherwise[0], otherwise[1], otherwise[0], otherwise[1]]
        } else {
            self.0
        }
    }
}

fn points(corners: &[[f64; 2]]) -> String {
    corners
        .iter()
        .map(|[x, y]| format!("{},{}", n(*x), n(*y)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A name as part of a class or an attribute: what a board's file lets a
/// name be is already plain, and anything else is escaped.
fn attr(text: &str) -> String {
    esc(text)
}

/// How far apart the things with no place are set, and how far under
/// the board.
const TRAY_GAP: i32 = 3_000;
const TRAY_UNDER: i32 = 8_000;
/// The least a row of them is wide.
const TRAY_WIDE: i32 = 100_000;

/// The board with a place given to everything that has none, in rows
/// under it; which those are; and the box they are in.
fn with_tray(board: &Board) -> (Board, Vec<bool>, Option<[i32; 4]>) {
    let mut set = board.clone();
    let extent = board.extent();
    let left = extent.map_or(0, |e| e[0]);
    let top = extent.map_or(0, |e| e[3] + TRAY_UNDER);
    let wide = extent.map_or(TRAY_WIDE, |e| (e[2] - e[0]).max(TRAY_WIDE));
    let (mut x, mut y, mut tall) = (left, top, 0);
    let mut unplaced = vec![false; board.parts.len()];
    let mut held: Option<[i32; 4]> = None;
    for (index, placed) in board.parts.iter().enumerate() {
        if placed.at.is_some() {
            continue;
        }
        let Some(footprint) = board.footprint(&placed.footprint) else {
            continue;
        };
        let [l, t, r, b] = footprint.courtyard;
        // Turned or on the back, it still fits a square of its longer
        // side; in the tray nothing is turned, so its own box will do.
        let lying = Placed {
            at: Some([0, 0]),
            ..placed.clone()
        };
        let corners = [[l, t], [r, t], [r, b], [l, b]].map(|corner| lying.point(corner));
        let xs = corners.iter().flatten().map(|corner| corner[0]);
        let ys = corners.iter().flatten().map(|corner| corner[1]);
        let (l, r) = (xs.clone().min().unwrap_or(l), xs.max().unwrap_or(r));
        let (t, b) = (ys.clone().min().unwrap_or(t), ys.max().unwrap_or(b));
        if x > left && x + (r - l) > left + wide {
            x = left;
            y += tall + TRAY_GAP;
            tall = 0;
        }
        set.parts[index].at = Some([x - l, y - t]);
        unplaced[index] = true;
        let around = [x, y, x + (r - l), y + (b - t)];
        held = Some(held.map_or(around, |all| {
            [
                all[0].min(around[0]),
                all[1].min(around[1]),
                all[2].max(around[2]),
                all[3].max(around[3]),
            ]
        }));
        x += (r - l) + TRAY_GAP;
        tall = tall.max(b - t);
    }
    (set, unplaced, held)
}

/// One pad of a placed thing, as SVG, and how far it reaches.
fn pad_svg(
    pen: Pen,
    placed: &Placed,
    pad: &super::footprint::Pad,
    known: Option<&PadAt>,
    held: &mut Held,
) -> String {
    let Some(centre) = placed.point(pad.at) else {
        return String::new();
    };
    let net = known.and_then(|known| known.net.as_deref());
    let mut tags = String::new();
    if let Some(net) = net {
        let _ = write!(tags, " data-net=\"{}\"", attr(net));
    }
    let free = if net.is_none() { " free" } else { "" };
    // A pad on the surface is on its part's side; one with a hole is on
    // every layer.
    let layer = if pad.drill > 0 {
        " th".to_owned()
    } else {
        format!(" l-{}", attr(&placed.side))
    };
    let [w, h] = pad.size;
    let c = pen.at(centre);
    held.add(c, mm(w.max(h)) / 2.0);
    let mut out = match pad.shape.as_str() {
        "round" => format!(
            "<circle class=\"pad{free}{layer}\"{tags} cx=\"{}\" cy=\"{}\" r=\"{}\"/>",
            n(c[0]),
            n(c[1]),
            n(mm(w.min(h)) / 2.0)
        ),
        "oval" => {
            // A line with round ends, as thick as the pad is narrow.
            let reach = (w.max(h) - w.min(h)) / 2;
            let along = if w >= h { [reach, 0] } else { [0, reach] };
            let ends = [-1, 1].map(|sign| {
                placed
                    .point([pad.at[0] + sign * along[0], pad.at[1] + sign * along[1]])
                    .map_or(c, |end| pen.at(end))
            });
            format!(
                "<line class=\"pad long{free}{layer}\"{tags} x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke-width=\"{}\"/>",
                n(ends[0][0]),
                n(ends[0][1]),
                n(ends[1][0]),
                n(ends[1][1]),
                n(mm(w.min(h)))
            )
        }
        _ => {
            let corners = [[-w, -h], [w, -h], [w, h], [-w, h]].map(|[dx, dy]| {
                placed
                    .point([pad.at[0] + dx / 2, pad.at[1] + dy / 2])
                    .map_or(c, |corner| pen.at(corner))
            });
            format!(
                "<polygon class=\"pad{free}{layer}\"{tags} points=\"{}\"/>",
                points(&corners)
            )
        }
    };
    if pad.drill > 0 {
        let _ = write!(
            out,
            "<circle class=\"drill\" cx=\"{}\" cy=\"{}\" r=\"{}\"/>",
            n(c[0]),
            n(c[1]),
            n(mm(pad.drill) / 2.0)
        );
    }
    out
}

/// A piece of text at a point, mirrored when it is on the side that is
/// not looked at: there it reads backwards, as through the board.
fn words(
    class: &str,
    at: [f64; 2],
    size: Option<f64>,
    turned: f64,
    mirrored: bool,
    content: &str,
) -> String {
    let size = size.map_or(String::new(), |size| format!(" font-size=\"{}\"", n(size)));
    let mut moves = Vec::new();
    if turned != 0.0 {
        // Counter-clockwise, where SVG turns clockwise.
        moves.push(format!("rotate({} {} {})", n(-turned), n(at[0]), n(at[1])));
    }
    if mirrored {
        moves.push(format!("translate({} 0) scale(-1 1)", n(2.0 * at[0])));
    }
    let turn = if moves.is_empty() {
        String::new()
    } else {
        format!(" transform=\"{}\"", moves.join(" "))
    };
    format!(
        "<text class=\"{class}\" x=\"{}\" y=\"{}\" text-anchor=\"middle\"{size}{turn}>{}</text>",
        n(at[0]),
        n(at[1]),
        esc(content)
    )
}

/// How long a run of points is.
fn length(run: &[Point]) -> f64 {
    run.windows(2)
        .map(|pair| f64::from(pair[1][0] - pair[0][0]).hypot(f64::from(pair[1][1] - pair[0][1])))
        .sum()
}

fn said_f(length: f64) -> String {
    said(length.round() as i32)
}

fn plural(count: usize, one: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {one}s")
    }
}

fn row(word: impl Into<String>, value: impl Into<String>) -> [String; 2] {
    [word.into(), value.into()]
}

/// One thing with a footprint, as a piece.
#[allow(clippy::too_many_arguments)]
fn placed_item(
    pen: Pen,
    placed: &Placed,
    footprint: &Footprint,
    key: Key<'_>,
    unplaced: bool,
    pads: &BTreeMap<(String, String), &PadAt>,
    about: &mut BTreeMap<String, Vec<[String; 2]>>,
) -> Option<Item> {
    let at = placed.at?;
    let name = key.to_string();
    let item_key = key_of(key);
    let mut held = Held::new();
    let [l, t, r, b] = footprint.courtyard;
    let corners =
        [[l, t], [r, t], [r, b], [l, b]].map(|corner| pen.at(placed.point(corner).unwrap_or(at)));
    for corner in corners {
        held.add(corner, 0.0);
    }
    let behind = (placed.side == "back") != pen.back;
    let mut svg = format!(
        "<g class=\"pcb part side-{}{}{}\" data-key=\"{}\">",
        attr(&placed.side),
        if behind { " behind" } else { "" },
        if unplaced { " unplaced" } else { "" },
        attr(&item_key)
    );
    let _ = write!(
        svg,
        "<polygon class=\"hit\" points=\"{}\"/>",
        points(&corners)
    );
    for line in &footprint.lines {
        let a = pen.at(placed.point([line[0], line[1]]).unwrap_or(at));
        let b = pen.at(placed.point([line[2], line[3]]).unwrap_or(at));
        held.add(a, 0.1);
        held.add(b, 0.1);
        let _ = write!(
            svg,
            "<line class=\"silk\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
            n(a[0]),
            n(a[1]),
            n(b[0]),
            n(b[1])
        );
    }
    for circle in &footprint.circles {
        let c = pen.at(placed.point([circle[0], circle[1]]).unwrap_or(at));
        held.add(c, mm(circle[2]) + 0.1);
        let _ = write!(
            svg,
            "<circle class=\"silk\" cx=\"{}\" cy=\"{}\" r=\"{}\"/>",
            n(c[0]),
            n(c[1]),
            n(mm(circle[2]))
        );
    }
    let mut rows = vec![row(
        name.clone(),
        if footprint.about.is_empty() {
            footprint.name.clone()
        } else {
            format!("{}: {}", footprint.name, footprint.about)
        },
    )];
    if unplaced {
        rows.push(row("place", "not placed yet"));
    } else {
        rows.push(row("at", format!("{}, {} mm", n(mm(at[0])), n(mm(at[1])))));
        rows.push(row("side", placed.side.clone()));
        if placed.rot != 0 {
            rows.push(row("turned", format!("{}°", placed.rot)));
        }
        if placed.locked {
            rows.push(row("locked", "stays where it is"));
        }
    }
    rows.push(row("takes", format!("{} by {}", said(r - l), said(b - t))));
    let mut listed = 0;
    for pad in &footprint.pads {
        let known = pads.get(&(name.clone(), pad.name.clone())).copied();
        svg.push_str(&pad_svg(pen, placed, pad, known, &mut held));
        // A pad of several pieces is said once.
        if footprint
            .pads
            .iter()
            .position(|other| other.name == pad.name)
            .is_some_and(|first| !std::ptr::eq(&footprint.pads[first], pad))
        {
            continue;
        }
        listed += 1;
        if listed > 16 {
            continue;
        }
        let what = match known {
            Some(known) => match (&known.net, known.pins.is_empty()) {
                (Some(net), false) => format!("{} on {net}", known.pins.join(", ")),
                (Some(net), true) => net.clone(),
                (None, false) => format!("{}, on no net", known.pins.join(", ")),
                (None, true) => "nothing".to_owned(),
            },
            None => "nothing".to_owned(),
        };
        rows.push(row(format!("pad {}", pad.name), what));
    }
    if listed > 16 {
        rows.push(row("pads", format!("{listed} in all")));
    }
    for hole in &footprint.holes {
        let c = pen.at(placed.point([hole[0], hole[1]]).unwrap_or(at));
        held.add(c, mm(hole[2]) / 2.0);
        let _ = write!(
            svg,
            "<circle class=\"drill\" cx=\"{}\" cy=\"{}\" r=\"{}\"/>",
            n(c[0]),
            n(c[1]),
            n(mm(hole[2]) / 2.0)
        );
    }
    // Its name, in the middle of the room it takes.
    let middle = pen.at(placed.point([(l + r) / 2, (t + b) / 2]).unwrap_or(at));
    let label = match key {
        Key::Part(reference) => reference,
        Key::Port(name) | Key::Pad(name) => name,
    };
    // Where a pad is in the way, above it all instead.
    let half = [label.chars().count() as f64 * 0.3, 0.5];
    let covered = footprint.pads.iter().any(|pad| {
        let c = pen.at(placed.point(pad.at).unwrap_or(at));
        let reach = mm(pad.size[0].max(pad.size[1])) / 2.0;
        (c[0] - middle[0]).abs() < half[0] + reach && (c[1] - middle[1]).abs() < half[1] + reach
    });
    let middle = if covered {
        let top = held.bounds(middle)[1] - 0.9;
        held.add([middle[0], top], 0.5);
        [middle[0], top]
    } else {
        middle
    };
    svg.push_str(&words("ref", middle, None, 0.0, behind, label));
    svg.push_str("</g>");
    about.insert(item_key.clone(), rows);
    Some(Item {
        key: item_key,
        svg,
        bounds: held.bounds(pen.at(at)),
    })
}

/// The drawing of a board that is for a circuit. Any board that can be
/// read can be drawn, finished or not.
pub fn drawing(board: &Board, circuit: &Circuit, catalogue: &[Part], seen: Seen<'_>) -> Drawing {
    let pen = Pen { back: seen.back };
    let layers = board.layer_names();
    let (set, unplaced, tray) = with_tray(board);
    let known = set.pads(circuit, catalogue);
    let pads: BTreeMap<(String, String), &PadAt> = known
        .iter()
        .map(|pad| ((pad.of.clone(), pad.pad.clone()), pad))
        .collect();
    let mut about = BTreeMap::new();
    let mut items = Vec::new();

    // The edge.
    if board.outline.len() >= 3 {
        let corners: Vec<[f64; 2]> = board.outline.iter().map(|point| pen.at(*point)).collect();
        let mut held = Held::new();
        for corner in &corners {
            held.add(*corner, 0.1);
        }
        let mut rows = Vec::new();
        if let Some([l, t, r, b]) = board.extent() {
            rows.push(row("board", format!("{} by {}", said(r - l), said(b - t))));
        }
        rows.push(row("copper", format!("{} layers", board.layers)));
        if let Some(known) = board.enclosure.as_deref().and_then(super::enclosure_named) {
            rows.push(row("for", known.line()));
        }
        about.insert("edge".to_owned(), rows);
        items.push(Item {
            key: "edge".to_owned(),
            svg: format!(
                "<g class=\"pcb edge\" data-key=\"edge\"><polygon class=\"shape\" points=\"{}\"/></g>",
                points(&corners)
            ),
            bounds: held.bounds([0.0, 0.0]),
        });
    }

    // A stripboard's strips, then its cuts and its links.
    if let Some(strips) = &board.strips {
        let hidden = seen
            .layers
            .is_some_and(|only| !only.iter().any(|layer| layer == "back"));
        let down = strips.run == "down";
        let pitch = f64::from(super::PITCH) / 1000.0;
        if !hidden {
            let mut svg = String::from("<g class=\"pcb copper l-back\" data-key=\"strips\">");
            let (count, long) = if down {
                (strips.across, strips.down)
            } else {
                (strips.down, strips.across)
            };
            for strip in 1..=count {
                // From the first hole to the last, a little less wide than
                // the pitch.
                let (first, last) = if down {
                    ([strip, 1], [strip, long])
                } else {
                    ([1, strip], [long, strip])
                };
                let (a, b) = (
                    pen.at(super::Strips::at(first)),
                    pen.at(super::Strips::at(last)),
                );
                let (left, top) = (a[0].min(b[0]) - pitch * 0.4, a[1].min(b[1]) - pitch * 0.4);
                let _ = write!(
                    svg,
                    "<rect class=\"strip\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
                    n(left),
                    n(top),
                    n((a[0] - b[0]).abs() + pitch * 0.8),
                    n((a[1] - b[1]).abs() + pitch * 0.8)
                );
            }
            for r in 1..=strips.down {
                for c in 1..=strips.across {
                    let at = pen.at(super::Strips::at([c, r]));
                    let _ = write!(
                        svg,
                        "<circle class=\"bore\" cx=\"{}\" cy=\"{}\" r=\"0.5\"/>",
                        n(at[0]),
                        n(at[1])
                    );
                }
            }
            svg.push_str("</g>");
            let corner = pen.at([
                i32::from(strips.across) * super::PITCH,
                i32::from(strips.down) * super::PITCH,
            ]);
            about.insert(
                "strips".to_owned(),
                vec![
                    row("strips", format!("running {}, on the back", strips.run)),
                    row(
                        "holes",
                        format!(
                            "{} across, {} down, 2.54 mm apart",
                            strips.across, strips.down
                        ),
                    ),
                    row("cuts", strips.cuts.len().to_string()),
                    row("links", strips.links.len().to_string()),
                ],
            );
            items.push(Item {
                svg,
                bounds: [corner[0].min(0.0), 0.0, corner[0].max(0.0), corner[1]],
                key: "strips".to_owned(),
            });
            for cut in &strips.cuts {
                let at = pen.at(super::Strips::at(*cut));
                let key = format!("cut:{}", super::hole_said(*cut));
                about.insert(
                    key.clone(),
                    vec![row(
                        "cut",
                        format!("the strip is cut at hole {}", super::hole_said(*cut)),
                    )],
                );
                items.push(Item {
                    svg: format!(
                        "<g class=\"pcb cut\" data-key=\"{}\"><circle cx=\"{}\" cy=\"{}\" \
                         r=\"1.1\"/><path d=\"M{} {}L{} {}M{} {}L{} {}\"/></g>",
                        attr(&key),
                        n(at[0]),
                        n(at[1]),
                        n(at[0] - 0.6),
                        n(at[1] - 0.6),
                        n(at[0] + 0.6),
                        n(at[1] + 0.6),
                        n(at[0] - 0.6),
                        n(at[1] + 0.6),
                        n(at[0] + 0.6),
                        n(at[1] - 0.6)
                    ),
                    bounds: [at[0] - 1.1, at[1] - 1.1, at[0] + 1.1, at[1] + 1.1],
                    key,
                });
            }
        }
        for link in &strips.links {
            let (a, b) = (
                pen.at(super::Strips::at(link[0])),
                pen.at(super::Strips::at(link[1])),
            );
            let said = format!(
                "{} to {}",
                super::hole_said(link[0]),
                super::hole_said(link[1])
            );
            let key = format!(
                "link:{}-{}",
                super::hole_said(link[0]),
                super::hole_said(link[1])
            );
            about.insert(
                key.clone(),
                vec![row(
                    "link",
                    format!("a wire from hole {said}, on the parts' side"),
                )],
            );
            items.push(Item {
                svg: format!(
                    "<g class=\"pcb link{}\" data-key=\"{}\"><line x1=\"{}\" y1=\"{}\" x2=\"{}\" \
                     y2=\"{}\"/><circle cx=\"{}\" cy=\"{}\" r=\"0.45\"/><circle cx=\"{}\" \
                     cy=\"{}\" r=\"0.45\"/></g>",
                    if seen.back { " behind" } else { "" },
                    attr(&key),
                    n(a[0]),
                    n(a[1]),
                    n(b[0]),
                    n(b[1]),
                    n(a[0]),
                    n(a[1]),
                    n(b[0]),
                    n(b[1])
                ),
                bounds: [
                    a[0].min(b[0]) - 0.5,
                    a[1].min(b[1]) - 0.5,
                    a[0].max(b[0]) + 0.5,
                    a[1].max(b[1]) + 0.5,
                ],
                key,
            });
        }
    }

    // What is kept free.
    for keepout in &board.keepouts {
        let [l, t, r, b] = keepout.area;
        let (a, c) = (pen.at([l, t]), pen.at([r, b]));
        let (left, right) = (a[0].min(c[0]), a[0].max(c[0]));
        let key = format!("keepout:{}", keepout.name);
        let mut rows = vec![
            row(
                keepout.name.clone(),
                if keepout.why.is_empty() {
                    "kept free".to_owned()
                } else {
                    format!("kept free: {}", keepout.why)
                },
            ),
            row("area", format!("{} by {}", said(r - l), said(b - t))),
        ];
        rows.push(row("at", format!("{}, {} mm", n(mm(l)), n(mm(t)))));
        about.insert(key.clone(), rows);
        items.push(Item {
            svg: format!(
                "<g class=\"pcb keepout\" data-key=\"{}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" \
                 height=\"{}\"/>{}</g>",
                attr(&key),
                n(left),
                n(a[1]),
                n(right - left),
                n(c[1] - a[1]),
                words(
                    "name",
                    [(left + right) / 2.0, a[1] + 1.0],
                    None,
                    0.0,
                    false,
                    &keepout.name
                )
            ),
            bounds: [left, a[1], right, c[1]],
            key,
        });
    }

    // Copper, the far side first so that the near side lies over it.
    let mut order: Vec<&String> = layers.iter().collect();
    if !seen.back {
        order.reverse();
    }
    for layer in order {
        if seen.layers.is_some_and(|only| !only.contains(layer)) {
            continue;
        }
        let mut nets: Vec<&str> = board
            .tracks
            .iter()
            .filter(|track| &track.layer == layer)
            .map(|track| track.net.as_str())
            .chain(
                board
                    .zones
                    .iter()
                    .filter(|zone| &zone.layer == layer)
                    .map(|zone| zone.net.as_str()),
            )
            .collect();
        nets.sort_unstable();
        nets.dedup();
        for net in nets {
            let key = format!("copper:{layer}:{net}");
            let mut held = Held::new();
            let mut svg = format!(
                "<g class=\"pcb copper l-{}\" data-key=\"{}\" data-net=\"{}\">",
                attr(layer),
                attr(&key),
                attr(net)
            );
            let zones: Vec<_> = board
                .zones
                .iter()
                .filter(|zone| &zone.layer == layer && zone.net == net)
                .collect();
            for zone in &zones {
                let corners: Vec<[f64; 2]> =
                    zone.outline.iter().map(|point| pen.at(*point)).collect();
                for corner in &corners {
                    held.add(*corner, 0.05);
                }
                let _ = write!(
                    svg,
                    "<polygon class=\"zone\" points=\"{}\"/>",
                    points(&corners)
                );
            }
            let tracks: Vec<_> = board
                .tracks
                .iter()
                .filter(|track| &track.layer == layer && track.net == net)
                .collect();
            let mut long = 0.0;
            let mut widths: Vec<i32> = Vec::new();
            for track in &tracks {
                let run: Vec<[f64; 2]> = track.points.iter().map(|point| pen.at(*point)).collect();
                for point in &run {
                    held.add(*point, mm(track.width) / 2.0);
                }
                long += length(&track.points);
                if !widths.contains(&track.width) {
                    widths.push(track.width);
                }
                let _ = write!(
                    svg,
                    "<polyline class=\"track\" points=\"{}\" stroke-width=\"{}\"/>",
                    points(&run),
                    n(mm(track.width))
                );
            }
            svg.push_str("</g>");
            widths.sort_unstable();
            let mut rows = vec![row(net, format!("copper on the {layer}"))];
            if !tracks.is_empty() {
                rows.push(row(
                    "tracks",
                    format!("{}, {} in all", tracks.len(), said_f(long)),
                ));
                rows.push(row(
                    "width",
                    widths
                        .iter()
                        .map(|width| said(*width))
                        .collect::<Vec<_>>()
                        .join(", "),
                ));
            }
            if !zones.is_empty() {
                rows.push(row("zones", zones.len().to_string()));
            }
            about.insert(key.clone(), rows);
            items.push(Item {
                key,
                svg,
                bounds: held.bounds([0.0, 0.0]),
            });
        }
    }

    // What has no place yet lies in a box under the board.
    if let Some([l, t, r, b]) = tray {
        let a = pen.at([l - TRAY_GAP, t - TRAY_GAP]);
        let c = pen.at([r + TRAY_GAP, b + TRAY_GAP]);
        let (left, right) = (a[0].min(c[0]), a[0].max(c[0]));
        let count = unplaced.iter().filter(|is| **is).count();
        items.push(Item {
            key: "tray".to_owned(),
            svg: format!(
                "<g class=\"pcb tray\" data-key=\"tray\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>\
                 <text x=\"{}\" y=\"{}\" text-anchor=\"start\">{}</text></g>",
                n(left),
                n(a[1]),
                n(right - left),
                n(c[1] - a[1]),
                n(left),
                n(a[1] - 1.4),
                esc(&format!("not placed yet: {count}"))
            ),
            bounds: [left, a[1] - 2.4, right, c[1]],
        });
        about.insert(
            "tray".to_owned(),
            vec![row("not placed yet", plural(count, "thing"))],
        );
    }

    // Parts, the far side's first.
    let mut near = Vec::new();
    for (index, placed) in set.parts.iter().enumerate() {
        let (Some(key), Some(footprint)) = (placed.key(), set.footprint(&placed.footprint)) else {
            continue;
        };
        let Some(item) = placed_item(
            pen,
            placed,
            footprint,
            key,
            unplaced[index],
            &pads,
            &mut about,
        ) else {
            continue;
        };
        if (placed.side == "back") == seen.back {
            near.push(item);
        } else {
            items.push(item);
        }
    }
    items.extend(near);

    for via in &board.vias {
        let c = pen.at(via.at);
        let key = format!("via:{},{}", via.at[0], via.at[1]);
        about.insert(
            key.clone(),
            vec![
                row("via", via.net.clone()),
                row("size", said(via.size)),
                row("drill", said(via.drill)),
            ],
        );
        items.push(Item {
            svg: format!(
                "<g class=\"pcb via\" data-key=\"{}\" data-net=\"{}\">\
                 <circle class=\"pad th\" data-net=\"{1}\" cx=\"{}\" cy=\"{}\" r=\"{}\"/>\
                 <circle class=\"drill\" cx=\"{2}\" cy=\"{3}\" r=\"{}\"/></g>",
                attr(&key),
                attr(&via.net),
                n(c[0]),
                n(c[1]),
                n(mm(via.size) / 2.0),
                n(mm(via.drill) / 2.0)
            ),
            bounds: grown([c[0], c[1], c[0], c[1]], mm(via.size) / 2.0),
            key,
        });
    }

    for hole in &board.holes {
        let c = pen.at(hole.at);
        let key = format!("hole:{},{}", hole.at[0], hole.at[1]);
        about.insert(key.clone(), {
            let mut rows = vec![
                row(
                    "hole",
                    format!(
                        "{}, {}",
                        said(hole.drill),
                        if hole.plated { "plated" } else { "not plated" }
                    ),
                ),
                row(
                    "at",
                    format!("{}, {} mm", n(mm(hole.at[0])), n(mm(hole.at[1]))),
                ),
            ];
            if hole.clear > 0 {
                rows.push(row("kept clear", format!("{} about it", said(hole.clear))));
            }
            rows
        });
        items.push(Item {
            svg: format!(
                "<g class=\"pcb hole\" data-key=\"{}\"><circle cx=\"{}\" cy=\"{}\" r=\"{}\"/>{}</g>",
                attr(&key),
                n(c[0]),
                n(c[1]),
                n(mm(hole.drill) / 2.0),
                if hole.clear > 0 {
                    format!(
                        "<circle class=\"clear\" cx=\"{}\" cy=\"{}\" r=\"{}\"/>",
                        n(c[0]),
                        n(c[1]),
                        n(mm(hole.drill) / 2.0 + mm(hole.clear))
                    )
                } else {
                    String::new()
                }
            ),
            bounds: grown(
                [c[0], c[1], c[0], c[1]],
                mm(hole.drill) / 2.0 + mm(hole.clear),
            ),
            key,
        });
    }

    // The connections still to make, a net at a time.
    let wires = board.airwires(circuit, catalogue);
    let mut nets: Vec<&str> = wires.iter().map(|wire| wire.net.as_str()).collect();
    nets.dedup();
    nets.sort_unstable();
    nets.dedup();
    for net in nets {
        let key = format!("air:{net}");
        let mut held = Held::new();
        let mut svg = format!(
            "<g class=\"pcb air\" data-key=\"{}\" data-net=\"{}\">",
            attr(&key),
            attr(net)
        );
        let of: Vec<_> = wires.iter().filter(|wire| wire.net == net).collect();
        let mut rows = vec![row(net, plural(of.len(), "connection") + " to make")];
        for wire in &of {
            let (a, b) = (pen.at(wire.a), pen.at(wire.b));
            held.add(a, 0.1);
            held.add(b, 0.1);
            let _ = write!(
                svg,
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
                n(a[0]),
                n(a[1]),
                n(b[0]),
                n(b[1])
            );
            if rows.len() <= 8 {
                rows.push(row(
                    format!("{} to {}", wire.from, wire.to),
                    said_f(length(&[wire.a, wire.b])),
                ));
            }
        }
        svg.push_str("</g>");
        about.insert(key.clone(), rows);
        items.push(Item {
            key,
            svg,
            bounds: held.bounds([0.0, 0.0]),
        });
    }

    for (index, text) in board.texts.iter().enumerate() {
        let c = pen.at(text.at);
        let key = format!("text:{index}");
        let behind = (text.side == "back") != seen.back;
        let tall = mm(text.size);
        let half = text.text.chars().count() as f64 * tall * 0.3;
        items.push(Item {
            svg: format!(
                "<g class=\"pcb words side-{}{}\" data-key=\"{}\">{}</g>",
                attr(&text.side),
                if behind { " behind" } else { "" },
                attr(&key),
                words(
                    "silk-text",
                    c,
                    Some(tall),
                    // Seen from the back, a turn goes the other way.
                    if seen.back {
                        -f64::from(text.rot)
                    } else {
                        f64::from(text.rot)
                    },
                    behind,
                    &text.text
                )
            ),
            bounds: [
                c[0] - half,
                c[1] - tall / 2.0,
                c[0] + half,
                c[1] + tall / 2.0,
            ],
            key,
        });
    }

    let all = items
        .iter()
        .fold(NOTHING, |all, item| join(all, item.bounds));
    let bounds = if all == NOTHING {
        [-10.0, -10.0, 10.0, 10.0]
    } else {
        grown(all, 3.0)
    };
    let mut of = BTreeMap::new();
    for device in devices(circuit) {
        if board.placed(Key::Part(&device.reference)).is_none() {
            continue;
        }
        for component in &device.components {
            of.insert(
                component.reference.clone(),
                key_of(Key::Part(&device.reference)),
            );
        }
    }
    Drawing {
        bounds,
        items,
        about,
        layers,
        of,
        back: seen.back,
    }
}

/// How a board is put on a sheet.
#[derive(Debug, Clone, Copy)]
pub struct Sheet<'a> {
    pub seen: Seen<'a>,
    pub palette: Palette,
    pub title: Option<&'a TitleBlock>,
}

/// The picture of a board: the canvas's pieces, text for text, with the
/// colours written out. Its size is in millimetres.
pub fn picture(board: &Board, circuit: &Circuit, catalogue: &[Part], sheet: &Sheet<'_>) -> Picture {
    picture_with(board, circuit, catalogue, sheet, &[], None, false)
}

/// The same with pieces laid over it, which are then shown (the warm
/// areas [`heat`] gives, the voltages [`readings`] gives), and with the
/// nets coloured by their class where `classes` is said.
pub fn picture_with(
    board: &Board,
    circuit: &Circuit,
    catalogue: &[Part],
    sheet: &Sheet<'_>,
    over: &[Item],
    marks: Option<&crate::mark::Marks>,
    classes: bool,
) -> Picture {
    let drawing = drawing(board, circuit, catalogue, sheet.seen);
    let mut style = STYLE.to_owned();
    if !over.is_empty() {
        style.push_str(".heat.pcb{display:inline}.pcb.reading .volts{display:inline}");
    }
    // With the heat, room for its marks and their legend.
    let laid: Vec<&Item> = over.iter().collect();
    let (view, legend) = match marks {
        Some(marks) => {
            let (view, legend) =
                crate::mark::in_view(marks, "pcb", drawing.bounds, &laid, HEAT_TEXT);
            (view, Some(legend))
        }
        None => (drawing.bounds, None),
    };
    if classes {
        // On a sheet nothing is of the class: the rules hold as they are.
        style.push_str(&classes_style(circuit).replace(".classes ", ""));
    }
    on_sheet(
        view,
        &style_in(&style, &sheet.palette),
        &sheet.palette,
        sheet.title,
        drawing
            .items
            .iter()
            .chain(over)
            .chain(legend.as_ref())
            .map(|item| item.svg.as_str()),
    )
}

/// The picture of a board with some of its parts marked: a ring round
/// each, and its reference beside it. What a step of a build solders.
pub fn picture_marked(
    board: &Board,
    circuit: &Circuit,
    catalogue: &[Part],
    sheet: &Sheet<'_>,
    references: &[&str],
) -> Picture {
    let drawing = drawing(board, circuit, catalogue, sheet.seen);
    let pen = Pen {
        back: sheet.seen.back,
    };
    let marks: Vec<String> = references
        .iter()
        .filter_map(|reference| {
            let [x, y] = pen.at(board.placed(Key::Part(reference))?.at?);
            // As large as the part's piece, where the drawing has it.
            let radius = drawing
                .items
                .iter()
                .find(|item| item.key == format!("part:{reference}"))
                .map_or(3.0, |item| {
                    let [l, t, r, b] = item.bounds;
                    ((r - l).min(b - t) / 2.0 + 1.2).clamp(2.0, 9.0)
                });
            Some(format!(
                "<g class=\"pcb step\"><circle cx=\"{}\" cy=\"{}\" r=\"{}\"/>\
                 <text x=\"{}\" y=\"{}\">{}</text></g>",
                n(x),
                n(y),
                n(radius),
                n(x + radius + 0.4),
                n(y - radius * 0.6),
                esc(reference)
            ))
        })
        .collect();
    let style = format!(
        "{STYLE}.pcb.step circle{{fill:none;stroke:{mark};stroke-width:0.45}}\
         .pcb.step text{{fill:{mark};font-family:ui-monospace,monospace;font-size:1.9px;\
         font-weight:600;paint-order:stroke;stroke:{paper};stroke-width:0.5}}",
        mark = sheet.palette.mark,
        paper = sheet.palette.paper
    );
    on_sheet(
        drawing.bounds,
        &style_in(&style, &sheet.palette),
        &sheet.palette,
        sheet.title,
        drawing
            .items
            .iter()
            .map(|item| item.svg.as_str())
            .chain(marks.iter().map(String::as_str)),
    )
}

/// The size of the letters of a part's heat on the board, in mm.
const HEAT_TEXT: f64 = 1.1;

/// The heat of the parts on the board, as pieces to lay over its
/// drawing: for each part that is placed the mark every drawing gives it
/// ([`crate::mark`]), an outline about its pads in its step's colour and
/// a tag beside them, clear of the other parts' pads, with its watts,
/// the share of what it may take, and how warm it gets. Everything said
/// of it is its title. They are hidden until asked for.
pub fn heat(
    board: &Board,
    circuit: &Circuit,
    catalogue: &[Part],
    marks: &crate::mark::Marks,
    seen: Seen<'_>,
) -> Vec<Item> {
    use crate::mark::{edge, tags};
    let pen = Pen { back: seen.back };
    let pads = board.pads(circuit, catalogue);
    // What a tag is to keep clear of: every pad, and the tags before it.
    let mut taken: Vec<[f64; 4]> = pads
        .iter()
        .map(|pad| {
            let [x, y] = pen.at(pad.at);
            [x - 1.0, y - 1.0, x + 1.0, y + 1.0]
        })
        .collect();
    // And the body between a part's pads, where its name is.
    let mut bodies: BTreeMap<&str, [f64; 4]> = BTreeMap::new();
    for pad in &pads {
        let [x, y] = pen.at(pad.at);
        let body = bodies.entry(pad.of.as_str()).or_insert([x, y, x, y]);
        *body = [
            body[0].min(x),
            body[1].min(y),
            body[2].max(x),
            body[3].max(y),
        ];
    }
    taken.extend(bodies.values().copied());
    // And everything a part is drawn as: its outline and its name.
    let drawn: BTreeMap<String, [f64; 4]> = drawing(board, circuit, catalogue, seen)
        .items
        .into_iter()
        .filter(|item| item.key.starts_with("part:"))
        .map(|item| (item.key, item.bounds))
        .collect();
    taken.extend(drawn.values().copied());
    let mut items = Vec::new();
    // What is near, over or without a rating is placed first: its tag
    // is the larger and matters the more, and has the nearest free place.
    let mut parts: Vec<&crate::mark::Mark> = marks.parts.iter().collect();
    parts.sort_by_key(|mark| mark.state == "fine");
    for mark in parts {
        let placed = board
            .placed(Key::Part(&mark.reference))
            .is_some_and(|placed| placed.at.is_some());
        let own: Vec<[f64; 2]> = pads
            .iter()
            .filter(|pad| pad.of == mark.reference)
            .map(|pad| pen.at(pad.at))
            .collect();
        if !placed || own.is_empty() {
            continue;
        }
        let about = own.iter().fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[l, t, r, b], at| [l.min(at[0]), t.min(at[1]), r.max(at[0]), b.max(at[1])],
        );
        let frame = [
            about[0] - 1.6,
            about[1] - 1.6,
            about[2] + 1.6,
            about[3] + 1.6,
        ];
        // Beside all the part is drawn as, not only its pads.
        let whole = drawn
            .get(&format!("part:{}", mark.reference))
            .map_or(frame, |drawn| join(frame, *drawn));
        let (plate, tag_bounds) = tags(mark, whole, HEAT_TEXT, 0.6, &mut taken);
        let svg = format!(
            "<g class=\"{}\" data-key=\"heat:{}\"><title>{}</title>{}{plate}</g>",
            mark.classes("pcb", marks.stale),
            esc(&mark.reference),
            esc(&mark.text),
            edge(mark, frame, 0.6),
        );
        items.push(Item {
            key: format!("heat:{}", mark.reference),
            svg,
            bounds: [
                frame[0].min(tag_bounds[0]) - 0.6,
                frame[1].min(tag_bounds[1]) - 0.6,
                frame[2].max(tag_bounds[2]) + 0.6,
                frame[3].max(tag_bounds[3]) + 0.6,
            ],
        });
    }
    // In the marks' own order, whatever order they were placed in.
    items.sort_by_key(|item: &Item| {
        marks
            .parts
            .iter()
            .position(|mark| item.key.strip_prefix("heat:") == Some(mark.reference.as_str()))
            .unwrap_or(usize::MAX)
    });
    items
}
