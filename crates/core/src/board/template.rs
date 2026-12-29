//! The drilling template of a board's enclosure: a sheet at full size
//! to tape on the box, with each hole's middle marked and a ruler to
//! hold the print to before anything is drilled.
//!
//! The face is drawn as it is seen from outside. The board hangs under
//! it by its controls with its back to the face, so what is on the left
//! of the board, seen from its front, is on the right of the face.

use std::fmt::Write as _;

use serde::Serialize;

use super::enclosure::enclosure_named;
use super::{Board, Key, Point, said};
use crate::circuit::Circuit;
use crate::enclosure::{Enclosure, EnclosureOp};
use crate::parts::Part;

/// The sheet: A4, upright, in micrometres.
pub const SHEET: [i32; 2] = [210_000, 297_000];
/// How long the ruler printed on the sheet is.
pub const RULER: i32 = 100_000;

/// One hole to drill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PanelHole {
    /// `face`, `end`, `left side`, `right side`.
    pub panel: &'static str,
    /// What comes through it: `RV1`, `in`, `footswitch`.
    pub what: String,
    /// From the panel's top left as it is drawn.
    pub at: [i32; 2],
    /// A round hole's diameter; nothing for a cut-out.
    pub drill: i32,
    /// A cut-out's width and height, as the panel is drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut: Option<[i32; 2]>,
}

/// A template: the sheet and the holes on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drilling {
    pub svg: String,
    pub holes: Vec<PanelHole>,
    /// What comes through a panel the sheet does not draw.
    pub elsewhere: Vec<String>,
}

struct Panel {
    name: &'static str,
    note: &'static str,
    /// Where it is on the sheet, and how large.
    at: [i32; 2],
    size: [i32; 2],
}

fn n(um: i32) -> String {
    let text = format!("{:.3}", f64::from(um) / 1000.0);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn esc(text: &str) -> String {
    crate::scene::showable(text)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl Board {
    /// The holes the board itself asks of the face: one for each control
    /// and lamp that is placed on it, where it comes through.
    pub fn face_holes(&self) -> Result<Vec<PanelHole>, String> {
        let Some(known) = self.enclosure.as_deref().and_then(enclosure_named) else {
            return Err(
                "the board is for no enclosure: `daudio board enclosure 125B` says which box, \
                 and its template can then be drawn"
                    .to_owned(),
            );
        };
        let mut holes = Vec::new();
        for placed in &self.parts {
            let (Some(key), Some(footprint)) = (placed.key(), self.footprint(&placed.footprint))
            else {
                continue;
            };
            let Some(panel) = footprint.panel else {
                continue;
            };
            let Some(on) = placed.point([panel[0], panel[1]]) else {
                continue;
            };
            let Key::Part(name) = key else {
                continue;
            };
            let [left, top, _, _] = self.extent().unwrap_or([0, 0, 0, 0]);
            holes.push(PanelHole {
                panel: "face",
                what: name.to_owned(),
                // Seen from outside, the board is seen from its back.
                at: [
                    known.board_at[0] + known.board[0] - (on[0] - left),
                    known.board_at[1] + (on[1] - top),
                ],
                drill: panel[2],
                cut: None,
            });
        }
        Ok(holes)
    }

    /// Where each control and lamp that is placed on the board comes
    /// through the face, for a board whose outline's rectangle has its
    /// corner at `corner` of the face as the face is seen from outside:
    /// what it is, where, and the hole it asks. The board's back is
    /// towards the face, so it is seen from its back.
    pub fn through_face(&self, corner: Point) -> Vec<(String, Point, i32)> {
        let Some([_, top, right, _]) = self.extent() else {
            return Vec::new();
        };
        self.parts
            .iter()
            .filter_map(|placed| {
                let Key::Part(name) = placed.key()? else {
                    return None;
                };
                let panel = self.footprint(&placed.footprint)?.panel?;
                let on = placed.point([panel[0], panel[1]])?;
                Some((
                    name.to_owned(),
                    [corner[0] + (right - on[0]), corner[1] + (on[1] - top)],
                    panel[2],
                ))
            })
            .collect()
    }

    /// The holes of the board's enclosure, for the circuit it is of: the
    /// board's own for its controls and lamps, and the enclosure's for
    /// everything else of the circuit that comes through the box. Where
    /// the project has an enclosure that is this box, they are its
    /// things where it has them; where it has none, they are where the
    /// enclosure's place all puts them for this circuit. With them, what
    /// comes through a panel the sheet does not draw.
    pub fn panel_holes(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        boxed: Option<&Enclosure>,
    ) -> Result<(Vec<PanelHole>, Vec<String>), String> {
        let mut holes = self.face_holes()?;
        let known = self
            .enclosure
            .as_deref()
            .and_then(enclosure_named)
            .ok_or("the board is for no enclosure")?;
        let [wide, long, deep] = known.outer;
        let same_box = |boxed: &&Enclosure| {
            matches!(&boxed.shape, Some(crate::enclosure::Shape::Box { name })
                if name.eq_ignore_ascii_case(known.name))
        };
        let boxed = match boxed.filter(same_box) {
            Some(boxed) => boxed.clone(),
            None => {
                let mut made = Enclosure::new();
                for op in [
                    EnclosureOp::Box {
                        name: known.name.to_owned(),
                    },
                    EnclosureOp::PlaceAll,
                ] {
                    made = made.changed_by(circuit, Some(self), catalogue, &op)?.0;
                }
                made
            }
        };
        let mut elsewhere = Vec::new();
        for item in &boxed.items {
            if holes.iter().any(|hole| hole.what == item.what) {
                continue;
            }
            let cut = item.cut_out();
            let [u, v] = item.at;
            // The enclosure sees each panel from outside with the top's
            // edge up; the sheet draws the end with the face's edge at
            // the bottom and the sides with the jacks' end up.
            let (panel, at, cut) = match item.panel.as_str() {
                "top" => ("face", [u, v], cut),
                "back" => ("end", [wide - u, deep - v], cut),
                "right" => ("right side", [v, long - u], cut.map(|[w, h]| [h, w])),
                "left" => ("left side", [v, u], cut.map(|[w, h]| [h, w])),
                other => {
                    elsewhere.push(format!("{} through the {other}", item.what));
                    continue;
                }
            };
            // A foot goes through nothing; a vent is many holes and a
            // transformer its bolts': the enclosure's own templates
            // draw those.
            match item.kind.as_str() {
                "foot" => continue,
                "vent" | "transformer" => {
                    elsewhere.push(format!("{}, {}", item.what, item.kind));
                    continue;
                }
                _ => {}
            }
            holes.push(PanelHole {
                panel,
                what: item.what.clone(),
                at,
                drill: if cut.is_some() { 0 } else { item.drill() },
                cut,
            });
        }
        Ok((holes, elsewhere))
    }

    /// The template as a sheet at full size: a millimetre of it is a
    /// millimetre of the box when it is printed at 100 %.
    pub fn drilling(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        boxed: Option<&Enclosure>,
    ) -> Result<Drilling, String> {
        let (holes, elsewhere) = self.panel_holes(circuit, catalogue, boxed)?;
        let known = self
            .enclosure
            .as_deref()
            .and_then(enclosure_named)
            .ok_or("the board is for no enclosure")?;
        let [wide, long, deep] = known.outer;
        let margin = 15_000;
        let top = 42_000;
        let mut panels = vec![
            Panel {
                name: "end",
                note: "the jacks' end, seen from outside, the face's edge at the bottom",
                at: [margin, top],
                size: [wide, deep],
            },
            Panel {
                name: "face",
                note: "the face, seen from outside, the jacks' end up",
                at: [margin, top + deep + 16_000],
                size: [wide, long],
            },
        ];
        for (index, name) in ["left side", "right side"].into_iter().enumerate() {
            if holes.iter().any(|hole| hole.panel == name) {
                panels.push(Panel {
                    name,
                    note: "a side, seen from outside, the jacks' end up, the face's edge at the left",
                    at: [
                        margin + wide + 14_000 + index as i32 * (deep + 14_000),
                        top + deep + 16_000,
                    ],
                    size: [deep, long],
                });
            }
        }
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" \
             viewBox=\"0 0 {w} {h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"#ffffff\"/>\
             <g font-family=\"monospace\" font-size=\"3\" fill=\"#16181b\">",
            w = n(SHEET[0]),
            h = n(SHEET[1])
        );
        let _ = write!(
            svg,
            "<text x=\"{}\" y=\"10\" font-size=\"4\">Drilling template, {}: {} by {} by {} mm</text>\
             <text x=\"{}\" y=\"15\">Print at 100 %, with no fitting to the page. Hold a ruler to \
             the line below: it is {} long.</text>",
            n(margin),
            esc(known.name),
            n(wide),
            n(long),
            n(deep),
            n(margin),
            said(RULER)
        );
        // The ruler, a tick every 10 mm.
        let _ = write!(
            svg,
            "<g stroke=\"#16181b\" stroke-width=\"0.15\" fill=\"none\"><path d=\"M{} 24H{}",
            n(margin),
            n(margin + RULER)
        );
        for tick in 0..=RULER / 10_000 {
            let _ = write!(
                svg,
                "M{} 24V{}",
                n(margin + tick * 10_000),
                if tick % 5 == 0 { "20" } else { "22" }
            );
        }
        svg.push_str("\"/></g>");
        for tick in [0, RULER / 2, RULER] {
            let _ = write!(
                svg,
                "<text x=\"{}\" y=\"28\" text-anchor=\"middle\">{}</text>",
                n(margin + tick),
                n(tick)
            );
        }
        for panel in &panels {
            let [x, y] = panel.at;
            let _ = write!(
                svg,
                "<text x=\"{}\" y=\"{}\" font-size=\"2.4\">{}</text><rect x=\"{}\" y=\"{}\" \
                 width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#16181b\" stroke-width=\"0.2\"/>",
                n(x),
                n(y - 1_500),
                esc(panel.note),
                n(x),
                n(y),
                n(panel.size[0]),
                n(panel.size[1])
            );
            // Its middle, to line the sheet up by.
            let _ = write!(
                svg,
                "<path d=\"M{} {}V{}\" stroke=\"#aab2bc\" stroke-width=\"0.1\" \
                 stroke-dasharray=\"2 1\"/>",
                n(x + panel.size[0] / 2),
                n(y),
                n(y + panel.size[1])
            );
            for hole in holes.iter().filter(|hole| hole.panel == panel.name) {
                let (cx, cy) = (x + hole.at[0], y + hole.at[1]);
                let (across, down) = hole.cut.map_or((hole.drill, hole.drill), |[w, h]| (w, h));
                let (reach_x, reach_y) = (across / 2 + 2_000, down / 2 + 2_000);
                match hole.cut {
                    Some([w, h]) => {
                        let _ = write!(
                            svg,
                            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" \
                             stroke=\"#16181b\" stroke-width=\"0.2\"/>",
                            n(cx - w / 2),
                            n(cy - h / 2),
                            n(w),
                            n(h)
                        );
                    }
                    None => {
                        let _ = write!(
                            svg,
                            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" \
                             stroke=\"#16181b\" stroke-width=\"0.2\"/>",
                            n(cx),
                            n(cy),
                            n(hole.drill / 2)
                        );
                    }
                }
                let _ = write!(
                    svg,
                    "<path d=\"M{} {}H{}M{} {}V{}\" stroke=\"#16181b\" \
                     stroke-width=\"0.1\"/><text x=\"{}\" y=\"{}\" text-anchor=\"middle\" \
                     font-size=\"2.4\">{} {}</text>",
                    n(cx - reach_x),
                    n(cy),
                    n(cx + reach_x),
                    n(cx),
                    n(cy - reach_y),
                    n(cy + reach_y),
                    n(cx),
                    n(cy + reach_y + 2_600),
                    esc(&hole.what),
                    match hole.cut {
                        Some([w, h]) => format!("{} by {}", n(w), n(h)),
                        None => n(hole.drill),
                    }
                );
            }
        }
        if !elsewhere.is_empty() {
            let _ = write!(
                svg,
                "<text x=\"{}\" y=\"33\" font-size=\"2.4\">Not on this sheet: {}. `daudio enclosure \
                 export` draws every panel.</text>",
                n(margin),
                esc(&elsewhere.join(", "))
            );
        }
        svg.push_str("</g></svg>");
        Ok(Drilling {
            svg,
            holes,
            elsewhere,
        })
    }
}
