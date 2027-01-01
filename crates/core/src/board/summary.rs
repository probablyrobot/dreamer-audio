//! A board in words, for the command and the agent.

use super::left::{Left, devices};
use super::{Board, Key, OffKey, said};
use crate::circuit::Circuit;
use crate::parts::Part;

fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// What is left, as lines: each thing to do, but the things with no
/// place yet together, since at the start that is all of them.
pub fn left_text(left: &[Left]) -> String {
    if left.is_empty() {
        return "nothing is left to do: the board is its circuit\n".to_owned();
    }
    let unplaced: Vec<&str> = left
        .iter()
        .filter(|left| left.what == "place" && left.text.ends_with("has no place yet"))
        .map(|left| left.about.as_str())
        .collect();
    let together = unplaced.len() > 3;
    let mut text = format!("left to do ({}):\n", left.len());
    let mut said_unplaced = false;
    for item in left {
        if together && item.what == "place" && item.text.ends_with("has no place yet") {
            if !said_unplaced {
                text.push_str(&format!(
                    "  {} have no place yet: {}\n",
                    plural(unplaced.len(), "thing"),
                    unplaced.join(", ")
                ));
                said_unplaced = true;
            }
            continue;
        }
        text.push_str(&format!("  {}\n", item.text));
    }
    text
}

impl Board {
    /// The board briefly: its size and layers, what is on it and where,
    /// and how much copper it has.
    pub fn summary(&self, circuit: &Circuit, catalogue: &[Part]) -> String {
        let size = self.extent().map_or_else(
            || "no outline yet".to_owned(),
            |[left, top, right, bottom]| {
                format!(
                    "{} by {}",
                    said(right - left).trim_end_matches(" mm"),
                    said(bottom - top)
                )
            },
        );
        let placed = self.parts.iter().filter(|part| part.at.is_some()).count();
        let mut text = format!(
            "board: {size}, {} copper layers; {} on it, {placed} placed; {}, {}, {}\n",
            self.layers,
            plural(self.parts.len(), "thing"),
            plural(self.tracks.len(), "track"),
            plural(self.vias.len(), "via"),
            plural(self.zones.len(), "zone"),
        );
        if !self.off.is_empty() {
            text.insert_str(
                text.len() - 1,
                &format!("; {} off the board", plural(self.off.len(), "thing")),
            );
        }
        let devices = devices(circuit);
        let pads = self.pads(circuit, catalogue);
        for part in &self.parts {
            let Some(key) = part.key() else { continue };
            let name = match key {
                Key::Part(reference) => devices
                    .iter()
                    .find(|device| device.reference == reference)
                    .map_or_else(|| reference.to_owned(), super::Device::said),
                Key::Port(name) => circuit
                    .ports
                    .iter()
                    .find(|port| port.name == name)
                    .map_or_else(
                        || key.to_string(),
                        |port| format!("{key} (net {})", port.net),
                    ),
                Key::Pad(_) => format!("{key} (net {})", part.net.as_deref().unwrap_or_default()),
            };
            let place = part.at.map_or_else(
                || "not placed".to_owned(),
                |at| {
                    let mut place = format!(
                        "at {}, {}",
                        said(at[0]).trim_end_matches(" mm"),
                        said(at[1])
                    );
                    if part.side != "front" {
                        place.push_str(&format!(", on the {}", part.side));
                    }
                    if part.rot != 0 {
                        place.push_str(&format!(", turned {}", part.rot));
                    }
                    if part.locked {
                        place.push_str(", locked");
                    }
                    place
                },
            );
            text.push_str(&format!("  {name}: {}, {place}\n", part.footprint));
            // Where it has a place, which pin is where.
            let own = key.to_string();
            let on: Vec<String> = pads
                .iter()
                .filter(|pad| pad.of == own && !pad.pins.is_empty())
                .map(|pad| format!("{}={}", pad.pad, pad.net.as_deref().unwrap_or("(two nets)")))
                .collect();
            if !on.is_empty() && matches!(key, Key::Part(_)) {
                text.push_str(&format!("    pads: {}\n", on.join(" ")));
            }
        }
        text.push_str(&self.off_text(circuit));
        for footprint in &self.footprints {
            text.push_str(&format!("  its own footprint {}", footprint.line()));
            if !footprint.licence.is_empty() || !footprint.source.is_empty() {
                text.push_str(&format!(
                    " (from {}, {})",
                    if footprint.source.is_empty() {
                        "an unnamed source"
                    } else {
                        &footprint.source
                    },
                    if footprint.licence.is_empty() {
                        "no licence stated"
                    } else {
                        &footprint.licence
                    },
                ));
            }
            text.push('\n');
        }
        text
    }
}

impl Board {
    /// What is off the board, in words: each thing, where it is, and
    /// where the wire of each of its pins goes. Nothing where nothing
    /// is off it.
    pub fn off_text(&self, circuit: &Circuit) -> String {
        let devices = devices(circuit);
        let wires = self.off_wires(circuit);
        let mut text = String::new();
        for off in &self.off {
            let Some(key) = off.key() else { continue };
            let name = match key {
                OffKey::Part(reference) => devices
                    .iter()
                    .find(|device| device.reference == reference)
                    .map_or_else(|| reference.to_owned(), super::Device::said),
                other => other.to_string(),
            };
            text.push_str(&format!("  {name}: {}", off.place_said()));
            if matches!(key, OffKey::Net(_)) {
                text.push_str(", joined by wire");
            }
            text.push('\n');
            let of = key.to_string();
            for wire in wires.iter().filter(|wire| wire.of == of) {
                text.push_str(&format!("    {}\n", wire.text));
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::BoardOp;

    #[test]
    fn a_board_is_said_briefly_and_what_is_left_after_it() {
        let circuit = Circuit::from_json(
            r#"{"format": 1, "components": [
                {"ref": "R1", "kind": "resistor", "value": "10k", "pins": {"1": "in", "2": "gnd"}}],
                "nets": [{"name": "gnd", "class": "ground"}],
                "ports": [{"name": "in", "kind": "input", "net": "in", "source": {"kind": "ideal"}}]}"#,
        )
        .unwrap();
        let (board, _) = Board::started(&circuit, &[]).unwrap();
        assert_eq!(
            board.summary(&circuit, &[]),
            "board: no outline yet, 2 copper layers; 3 things on it, 0 placed; 0 tracks, 0 vias, \
             0 zones\n  R1 (resistor, 10k): AXIAL-10.16, not placed\n  port in (net in): WIRE-1, \
             not placed\n  pad gnd (net gnd): WIRE-1, not placed\n"
        );
        assert_eq!(
            left_text(&board.left(&circuit, &[])),
            "left to do (4):\n  the board has no outline: say its size\n  R1 (AXIAL-10.16) has \
             no place yet\n  port in (WIRE-1) has no place yet\n  pad gnd (WIRE-1) has no place \
             yet\n"
        );
        let (mut board, _) = board
            .changed_by(
                &[BoardOp::Outline {
                    points: vec![[0, 0], [30_000, 0], [30_000, 20_000], [0, 20_000]],
                }],
                &circuit,
                &[],
            )
            .unwrap();
        board.parts[0].at = Some([15_000, 10_000]);
        board.parts[0].rot = 90;
        board.parts[0].side = "back".to_owned();
        let said = board.summary(&circuit, &[]);
        assert!(said.starts_with("board: 30 by 20 mm, 2 copper layers; 3 things on it, 1 placed"));
        assert!(
            said.contains(
                "  R1 (resistor, 10k): AXIAL-10.16, at 15, 10 mm, on the back, turned 90\n    \
                 pads: 1=in 2=gnd\n"
            ),
            "{said}"
        );
        assert_eq!(
            left_text(&[]),
            "nothing is left to do: the board is its circuit\n"
        );
        // Many things with no place are said together.
        let many: Vec<Left> = (1..=5)
            .map(|index| Left {
                what: "place",
                about: format!("R{index}"),
                text: format!("R{index} (AXIAL-10.16) has no place yet"),
            })
            .collect();
        assert_eq!(
            left_text(&many),
            "left to do (5):\n  5 things have no place yet: R1, R2, R3, R4, R5\n"
        );
    }
}
