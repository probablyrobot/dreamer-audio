//! What a box is made from: a sheet for each panel at full size, to
//! drill through or to hand to whoever drills; the words on a panel as
//! artwork; and the flat pattern of what is cut from sheet or board, as
//! SVG and as DXF. All of it is text made with no I/O, the same bytes
//! every time, with no date in it.

use std::f64::consts::FRAC_PI_2;
use std::fmt::Write as _;

use super::{Enclosure, Opening, Shape};
use crate::board::{RULER, SHEET, said};

/// A page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    /// The panel it is of.
    pub name: String,
    pub svg: String,
    /// The page, across and down. A4 where the panel fits one.
    pub size: [i32; 2],
}

/// What is cut flat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flat {
    pub svg: String,
    pub dxf: String,
    /// The sheet it takes, across and down.
    pub size: [i32; 2],
    /// How many bends there are in it.
    pub bends: usize,
    /// What it is and what it assumes, in a sentence.
    pub about: String,
}

/// The inside radius a bend is taken to have, as a share of the sheet's
/// thickness, and where in the thickness its length does not change.
/// A shop's own figures go before these: ask it.
pub const BEND_RADIUS: f64 = 1.0;
pub const K_FACTOR: f64 = 0.4;

/// How much shorter a blank is than the two outside lengths a bend
/// joins, for a right angle in sheet this thick.
pub fn bend_deduction(thickness: i32) -> i32 {
    let t = f64::from(thickness);
    let radius = BEND_RADIUS * t;
    let allowance = FRAC_PI_2 * (radius + K_FACTOR * t);
    (2.0 * (radius + t) - allowance).round() as i32
}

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
}

const MARGIN: i32 = 15_000;
const HEAD: i32 = 42_000;
const INK: &str = "#16181b";

/// How a panel is seen, for the note over its drawing.
pub(super) fn seen(panel: &str) -> &'static str {
    match panel {
        "top" => "the top, seen from outside, its back edge up",
        "bottom" => "the bottom, seen from outside, its back edge up",
        "front" => "the front, seen from outside, the top's edge up",
        "back" => "the back, seen from outside, the top's edge up",
        "left" => "the left side, seen from outside, the top's edge up",
        _ => "the right side, seen from outside, the top's edge up",
    }
}

/// The page a panel of this size goes on.
fn page(size: [i32; 2]) -> [i32; 2] {
    let needs = [size[0] + 2 * MARGIN, size[1] + HEAD + MARGIN];
    let landscape = [SHEET[1], SHEET[0]];
    if needs[0] <= SHEET[0] && needs[1] <= SHEET[1] {
        SHEET
    } else if needs[0] <= landscape[0] && needs[1] <= landscape[1] {
        landscape
    } else {
        [needs[0].max(SHEET[0]), needs[1].max(SHEET[1])]
    }
}

fn open(svg: &mut String, size: [i32; 2]) {
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" \
         viewBox=\"0 0 {w} {h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"#ffffff\"/>\
         <g font-family=\"monospace\" font-size=\"3\" fill=\"{INK}\">",
        w = n(size[0]),
        h = n(size[1])
    );
}

/// The line to hold a ruler to, a tick every 10 mm.
fn ruler(svg: &mut String) {
    let _ = write!(
        svg,
        "<text x=\"{}\" y=\"15\">Print at 100 %, with no fitting to the page. Hold a ruler to the \
         line below: it is {} long.</text><g stroke=\"{INK}\" stroke-width=\"0.15\" \
         fill=\"none\"><path d=\"M{} 24H{}",
        n(MARGIN),
        said(RULER),
        n(MARGIN),
        n(MARGIN + RULER)
    );
    for tick in 0..=RULER / 10_000 {
        let _ = write!(
            svg,
            "M{} 24V{}",
            n(MARGIN + tick * 10_000),
            if tick % 5 == 0 { "20" } else { "22" }
        );
    }
    svg.push_str("\"/></g>");
    for tick in [0, RULER / 2, RULER] {
        let _ = write!(
            svg,
            "<text x=\"{}\" y=\"28\" text-anchor=\"middle\">{}</text>",
            n(MARGIN + tick),
            n(tick)
        );
    }
}

/// A hole or a cut-out as an outline, its middle at `at`.
fn outline(svg: &mut String, opening: &Opening, at: [i32; 2], stroke: &str) {
    match opening.cut {
        Some([w, h]) => {
            let _ = write!(
                svg,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" \
                 stroke=\"{stroke}\" stroke-width=\"0.2\"/>",
                n(at[0] - w / 2),
                n(at[1] - h / 2),
                n(w),
                n(h)
            );
        }
        None => {
            let _ = write!(
                svg,
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"{stroke}\" \
                 stroke-width=\"0.2\"/>",
                n(at[0]),
                n(at[1]),
                n(opening.drill / 2)
            );
        }
    }
}

impl Enclosure {
    /// A sheet for each panel that has anything on it, at full size: a
    /// millimetre of it is a millimetre of the box when it is printed at
    /// 100 %. Each hole has its middle marked, and what it is for and
    /// its size beside it once.
    pub fn sheets(&self) -> Vec<Sheet> {
        let Some(shape) = &self.shape else {
            return Vec::new();
        };
        let openings = self.openings();
        let mut sheets = Vec::new();
        for panel in shape.panels() {
            let Some(size) = shape.panel(panel) else {
                continue;
            };
            let on: Vec<&Opening> = openings.iter().filter(|o| o.panel == *panel).collect();
            let words: Vec<_> = self.legends.iter().filter(|l| l.panel == *panel).collect();
            if on.is_empty() && words.is_empty() {
                continue;
            }
            let page = page(size);
            let mut svg = String::new();
            open(&mut svg, page);
            let _ = write!(
                svg,
                "<text x=\"{}\" y=\"10\" font-size=\"4\">Drilling template: {}, {} by {} mm</text>",
                n(MARGIN),
                esc(panel),
                n(size[0]),
                n(size[1])
            );
            ruler(&mut svg);
            let (x, y) = (MARGIN, HEAD);
            let _ = write!(
                svg,
                "<text x=\"{}\" y=\"{}\" font-size=\"2.4\">{}</text><rect x=\"{}\" y=\"{}\" \
                 width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"{INK}\" stroke-width=\"0.2\"/>\
                 <path d=\"M{} {}V{}M{} {}H{}\" stroke=\"#aab2bc\" stroke-width=\"0.1\" \
                 stroke-dasharray=\"2 1\"/>",
                n(x),
                n(y - 1_500),
                seen(panel),
                n(x),
                n(y),
                n(size[0]),
                n(size[1]),
                n(x + size[0] / 2),
                n(y),
                n(y + size[1]),
                n(x),
                n(y + size[1] / 2),
                n(x + size[0])
            );
            let mut named: Vec<&str> = Vec::new();
            for opening in &on {
                let at = [x + opening.at[0], y + opening.at[1]];
                outline(&mut svg, opening, at, INK);
                let reach = match opening.cut {
                    Some([w, h]) => w.max(h) / 2,
                    None => opening.drill / 2,
                } + 2_000;
                let _ = write!(
                    svg,
                    "<path d=\"M{} {}H{}M{} {}V{}\" stroke=\"{INK}\" stroke-width=\"0.1\"/>",
                    n(at[0] - reach),
                    n(at[1]),
                    n(at[0] + reach),
                    n(at[0]),
                    n(at[1] - reach),
                    n(at[1] + reach)
                );
                // A vent's holes are named once.
                if named.contains(&opening.what.as_str()) {
                    continue;
                }
                named.push(&opening.what);
                let size = match opening.cut {
                    Some([w, h]) => format!("{} x {}", n(w), n(h)),
                    None => n(opening.drill),
                };
                let _ = write!(
                    svg,
                    "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"2.4\">{} {}</text>",
                    n(at[0]),
                    n(at[1] + reach + 2_600),
                    esc(&opening.what),
                    size
                );
            }
            for legend in &words {
                let _ = write!(
                    svg,
                    "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"{}\" \
                     fill=\"#7a828c\">{}</text>",
                    n(x + legend.at[0]),
                    n(y + legend.at[1]),
                    n(legend.height.unwrap_or(3_000)),
                    esc(&legend.text)
                );
            }
            svg.push_str("</g></svg>");
            sheets.push(Sheet {
                name: (*panel).to_owned(),
                svg,
                size: page,
            });
        }
        sheets
    }

    /// The words of each panel that has any, at full size, with the
    /// panel's edge and its holes drawn thin to lay it by: artwork for a
    /// decal, a print or an engraver.
    pub fn legend_art(&self) -> Vec<Sheet> {
        let Some(shape) = &self.shape else {
            return Vec::new();
        };
        let openings = self.openings();
        let mut sheets = Vec::new();
        for panel in shape.panels() {
            let Some(size) = shape.panel(panel) else {
                continue;
            };
            let words: Vec<_> = self.legends.iter().filter(|l| l.panel == *panel).collect();
            if words.is_empty() {
                continue;
            }
            // The panel alone is the page: it is laid on the panel.
            let mut svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" \
                 viewBox=\"0 0 {w} {h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"none\" \
                 stroke=\"#aab2bc\" stroke-width=\"0.1\"/>",
                w = n(size[0]),
                h = n(size[1])
            );
            for opening in openings.iter().filter(|o| o.panel == *panel) {
                outline(&mut svg, opening, opening.at, "#aab2bc");
            }
            svg.push_str("<g font-family=\"sans-serif\" text-anchor=\"middle\" fill=\"#000000\">");
            for legend in &words {
                let _ = write!(
                    svg,
                    "<text x=\"{}\" y=\"{}\" font-size=\"{}\">{}</text>",
                    n(legend.at[0]),
                    n(legend.at[1]),
                    n(legend.height.unwrap_or(3_000)),
                    esc(&legend.text)
                );
            }
            svg.push_str("</g></svg>");
            sheets.push(Sheet {
                name: (*panel).to_owned(),
                svg,
                size,
            });
        }
        sheets
    }

    /// What is cut flat: a folded tray's one blank with its bend lines,
    /// an extrusion's two end panels, a cabinet's six boards. None for a
    /// cast box, which is only drilled. Seen from outside.
    pub fn flat(&self) -> Option<Flat> {
        let shape = self.shape.as_ref()?;
        let [x, y, z] = shape.size()?;
        let openings = self.openings();
        // Closed outlines, lines to bend at, and the openings, all in
        // the flat's own coordinates.
        let mut cuts: Vec<Vec<[i32; 2]>> = Vec::new();
        let mut bends: Vec<[[i32; 2]; 2]> = Vec::new();
        let mut holes: Vec<(Opening, [i32; 2])> = Vec::new();
        let size;
        let about;
        match shape {
            Shape::Box { .. } => return None,
            Shape::Folded { thickness, .. } => {
                let deduction = bend_deduction(*thickness);
                // A flange's flat length, and the top's between bends.
                let flange = z - deduction / 2;
                let (wide, long) = (x - deduction, y - deduction);
                size = [wide + 2 * flange, long + 2 * flange];
                let (l, r, t, b) = (flange, flange + wide, flange, flange + long);
                // A cross: the top with a flange on each edge, the
                // corners cut away.
                cuts.push(vec![
                    [l, 0],
                    [r, 0],
                    [r, t],
                    [size[0], t],
                    [size[0], b],
                    [r, b],
                    [r, size[1]],
                    [l, size[1]],
                    [l, b],
                    [0, b],
                    [0, t],
                    [l, t],
                ]);
                bends = vec![
                    [[l, t], [r, t]],
                    [[l, b], [r, b]],
                    [[l, t], [l, b]],
                    [[r, t], [r, b]],
                ];
                let half = deduction / 2;
                for opening in &openings {
                    let (u, v) = (opening.at[0], opening.at[1]);
                    let at = match opening.panel.as_str() {
                        "top" => [l + u - half, t + v - half],
                        "back" => [l + (x - u) - half, z - v],
                        "front" => [l + u - half, size[1] - (z - v)],
                        "left" => [z - v, t + u - half],
                        "right" => [size[0] - (z - v), t + (y - u) - half],
                        _ => continue,
                    };
                    // A side seen from outside is turned on the flat.
                    let turned = matches!(opening.panel.as_str(), "left" | "right");
                    let mut laid = opening.clone();
                    if turned {
                        laid.cut = laid.cut.map(|[w, h]| [h, w]);
                    }
                    holes.push((laid, at));
                }
                about = format!(
                    "one blank of {} sheet, {} by {}, seen from outside, with four bends down of \
                     90 degrees; the bends are taken to have an inside radius of the sheet's \
                     thickness and a K factor of {K_FACTOR}, which takes {} from each: ask the \
                     shop for its own",
                    said(*thickness),
                    said(size[0]),
                    said(size[1]),
                    said(deduction)
                );
            }
            Shape::Extrusion { .. } | Shape::Cabinet { .. } => {
                let pieces: &[&str] = if matches!(shape, Shape::Extrusion { .. }) {
                    &["front", "back"]
                } else {
                    &super::PANELS
                };
                let gap = 10_000;
                let mut left = 0;
                let mut tall = 0;
                for panel in pieces {
                    let [w, h] = shape.panel(panel)?;
                    cuts.push(vec![[left, 0], [left + w, 0], [left + w, h], [left, h]]);
                    for opening in openings.iter().filter(|o| o.panel == *panel) {
                        holes.push((opening.clone(), [left + opening.at[0], opening.at[1]]));
                    }
                    left += w + gap;
                    tall = tall.max(h);
                }
                size = [left - gap, tall];
                about = format!(
                    "{} pieces of {} material, each seen from outside, in this order: {}; they \
                     are the panels' outside sizes, with nothing taken off for how they are \
                     joined",
                    pieces.len(),
                    said(shape.thickness()),
                    pieces.join(", ")
                );
            }
        }

        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" \
             viewBox=\"0 0 {w} {h}\"><g fill=\"none\" stroke=\"#000000\" stroke-width=\"0.2\">",
            w = n(size[0]),
            h = n(size[1])
        );
        // DXF in millimetres, Y up, as a cutter reads it.
        let mut dxf = String::from("0\nSECTION\n2\nENTITIES\n");
        let flip = |point: [i32; 2]| [point[0], size[1] - point[1]];
        let line = |dxf: &mut String, layer: &str, from: [i32; 2], to: [i32; 2]| {
            let (from, to) = (flip(from), flip(to));
            let _ = write!(
                dxf,
                "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
                n(from[0]),
                n(from[1]),
                n(to[0]),
                n(to[1])
            );
        };
        for cut in &cuts {
            let d: String = cut
                .iter()
                .enumerate()
                .map(|(index, point)| {
                    format!(
                        "{}{} {}",
                        if index == 0 { "M" } else { "L" },
                        n(point[0]),
                        n(point[1])
                    )
                })
                .collect();
            let _ = write!(svg, "<path class=\"cut\" d=\"{d}Z\"/>");
            for (index, point) in cut.iter().enumerate() {
                line(&mut dxf, "CUT", *point, cut[(index + 1) % cut.len()]);
            }
        }
        for (opening, at) in &holes {
            match opening.cut {
                Some([w, h]) => {
                    let _ = write!(
                        svg,
                        "<rect class=\"cut\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
                        n(at[0] - w / 2),
                        n(at[1] - h / 2),
                        n(w),
                        n(h)
                    );
                    let corners = [
                        [at[0] - w / 2, at[1] - h / 2],
                        [at[0] + w / 2, at[1] - h / 2],
                        [at[0] + w / 2, at[1] + h / 2],
                        [at[0] - w / 2, at[1] + h / 2],
                    ];
                    for index in 0..4 {
                        line(&mut dxf, "CUT", corners[index], corners[(index + 1) % 4]);
                    }
                }
                None => {
                    let _ = write!(
                        svg,
                        "<circle class=\"cut\" cx=\"{}\" cy=\"{}\" r=\"{}\"/>",
                        n(at[0]),
                        n(at[1]),
                        n(opening.drill / 2)
                    );
                    let middle = flip(*at);
                    let _ = write!(
                        dxf,
                        "0\nCIRCLE\n8\nCUT\n10\n{}\n20\n{}\n40\n{}\n",
                        n(middle[0]),
                        n(middle[1]),
                        n(opening.drill / 2)
                    );
                }
            }
        }
        for [from, to] in &bends {
            let _ = write!(
                svg,
                "<path class=\"bend\" stroke=\"#1668c7\" stroke-dasharray=\"3 1.5\" \
                 d=\"M{} {}L{} {}\"/>",
                n(from[0]),
                n(from[1]),
                n(to[0]),
                n(to[1])
            );
            line(&mut dxf, "BEND", *from, *to);
        }
        svg.push_str("</g></svg>");
        dxf.push_str("0\nENDSEC\n0\nEOF\n");
        Some(Flat {
            svg,
            dxf,
            size,
            bends: bends.len(),
            about,
        })
    }
}
