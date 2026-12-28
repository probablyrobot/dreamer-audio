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
use super::{Board, Key, said};

/// The sheet: A4, upright, in micrometres.
pub const SHEET: [i32; 2] = [210_000, 297_000];
/// How long the ruler printed on the sheet is.
pub const RULER: i32 = 100_000;
/// The holes a jack's bush, a supply socket and a footswitch's bush
/// take: the enclosure's kinds' own (`enclosure::ITEM_KINDS`), which say
/// whose sheets they are, and a test holds these to them.
pub const JACK: i32 = 9_200;
pub const SOCKET: i32 = 12_800;
pub const FOOTSWITCH: i32 = 12_500;

/// One hole to drill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PanelHole {
    /// `face`, `end`, `left side`, `right side`.
    pub panel: &'static str,
    /// What comes through it: `RV1`, `in`, `footswitch`.
    pub what: String,
    /// From the panel's top left as it is drawn.
    pub at: [i32; 2],
    pub drill: i32,
}

/// A template: the sheet and the holes on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drilling {
    pub svg: String,
    pub holes: Vec<PanelHole>,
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
    /// The holes of the enclosure: one for each control and lamp that is
    /// placed, where it comes through the face, and the box's own for
    /// the jacks, the supply socket and the footswitch.
    pub fn panel_holes(&self) -> Result<Vec<PanelHole>, String> {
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
            });
        }
        let [wide, long, deep] = known.outer;
        holes.push(PanelHole {
            panel: "face",
            what: "footswitch".to_owned(),
            at: [wide / 2, long - 20_000],
            drill: FOOTSWITCH,
        });
        holes.push(PanelHole {
            panel: "end",
            what: "supply".to_owned(),
            at: [wide / 2, deep / 2],
            drill: SOCKET,
        });
        if let Some(from_side) = known.end_jacks() {
            // The input is on the right of the face, as a pedal has it.
            // Seen from outside the end with the face down, as it is
            // drawn, that is the right too: turning the box over and
            // walking round it each swap the sides once.
            for (what, x) in [("in", wide - from_side), ("out", from_side)] {
                holes.push(PanelHole {
                    panel: "end",
                    what: what.to_owned(),
                    at: [x, deep / 2],
                    drill: JACK,
                });
            }
        } else {
            // Too narrow for three across: the jacks go through the
            // sides, under the board's end.
            for (panel, what) in [("right side", "in"), ("left side", "out")] {
                holes.push(PanelHole {
                    panel,
                    what: what.to_owned(),
                    at: [deep / 2 + 3_000, long - 38_000],
                    drill: JACK,
                });
            }
        }
        Ok(holes)
    }

    /// The template as a sheet at full size: a millimetre of it is a
    /// millimetre of the box when it is printed at 100 %.
    pub fn drilling(&self) -> Result<Drilling, String> {
        let holes = self.panel_holes()?;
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
                let reach = hole.drill / 2 + 2_000;
                let _ = write!(
                    svg,
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"#16181b\" \
                     stroke-width=\"0.2\"/><path d=\"M{} {}H{}M{} {}V{}\" stroke=\"#16181b\" \
                     stroke-width=\"0.1\"/><text x=\"{}\" y=\"{}\" text-anchor=\"middle\" \
                     font-size=\"2.4\">{} {}</text>",
                    n(cx),
                    n(cy),
                    n(hole.drill / 2),
                    n(cx - reach),
                    n(cy),
                    n(cx + reach),
                    n(cx),
                    n(cy - reach),
                    n(cy + reach),
                    n(cx),
                    n(cy + reach + 2_600),
                    esc(&hole.what),
                    n(hole.drill)
                );
            }
        }
        svg.push_str("</g></svg>");
        Ok(Drilling { svg, holes })
    }
}
