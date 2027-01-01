//! Placing everything at once.
//!
//! Controls and lamps go where they come through the enclosure's face,
//! on the back of the board, which is the side that faces it. Pads for
//! wires go to the edges: inputs at the left, outputs at the right,
//! supplies and grounds along the bottom. Everything else is set out on
//! the front in columns from the left, in the order the signal passes
//! through the stages and, within a stage, as the schematic has it from
//! left to right, with a capacitor that decouples a device straight
//! after that device.
//!
//! What is locked stays where it is, and nothing is put in its way or in
//! a keep-out. It is a start to work from, the same every time for the
//! same board and circuit; it does not look for the shortest wiring.

use super::enclosure::{controls_across, lamps_across};
use super::left::devices;
use super::room::{Room, overlap};
use super::{Board, Footprint, Key, Point};
use crate::circuit::{Circuit, natural_order};

/// How far apart two rooms on one side are set, how far from the edge,
/// and the grid a place is on: a twentieth of an inch.
const GAP: i32 = 500;
const EDGE: i32 = 1_000;
const GRID: i32 = 1_270;

/// The least and the next multiple of the grid.
fn snapped(value: i32) -> i32 {
    value.div_euclid(GRID / 2) * (GRID / 2)
        + if value.rem_euclid(GRID / 2) == 0 {
            0
        } else {
            GRID / 2
        }
}

/// What a thing on the board is, for placing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Control,
    Lamp,
    In,
    Out,
    Low,
    Part,
}

struct Placer<'a> {
    board: &'a mut Board,
    /// The area to fill: left, top, right, bottom.
    area: [i32; 4],
    /// The rooms taken so far.
    taken: Vec<Room>,
}

impl Placer<'_> {
    /// The room `index` would take at `at`, if it has a footprint.
    fn room(&self, index: usize, at: Point) -> Option<Room> {
        let mut placed = self.board.parts[index].clone();
        placed.at = Some(at);
        Room::of(&placed, self.board.footprint(&placed.footprint)?)
    }

    /// Whether `index` can be at `at`: on the board with a margin, in no
    /// keep-out, over no hole and in nothing's way.
    fn fits(&self, index: usize, at: Point) -> bool {
        let Some(room) = self.room(index, at) else {
            return false;
        };
        let [l, t, r, b] = room.yard;
        let [al, at_, ar, ab] = self.area;
        l >= al + EDGE
            && t >= at_ + EDGE
            && r <= ar - EDGE
            && b <= ab - EDGE
            && self.board.holds([l - EDGE, t - EDGE, r + EDGE, b + EDGE])
            && !self
                .board
                .keepouts
                .iter()
                .any(|keepout| overlap(keepout.area, room.yard))
            && self.board.hole_in(room.yard).is_none()
            && !self.taken.iter().any(|other| room.clashes(other, GAP))
    }

    fn put(&mut self, index: usize, at: Point) {
        self.board.parts[index].at = Some(at);
        if let Some(room) = self.room(index, at) {
            self.taken.push(room);
        }
    }

    /// Puts `index` at `at`, or as near along `step` as it fits; at `at`
    /// all the same if it fits nowhere along there.
    fn put_near(&mut self, index: usize, at: Point, step: Point) {
        let found = (0..80)
            .flat_map(|n| [n, -n])
            .map(|n| [at[0] + n * step[0], at[1] + n * step[1]])
            .find(|at| self.fits(index, *at));
        self.put(index, found.unwrap_or(at));
    }
}

impl Board {
    /// Places everything that is not locked, and says what it did.
    pub(crate) fn place_all(&mut self, circuit: &Circuit) -> Vec<String> {
        let all = devices(circuit);
        let kind_of = |reference: &str| {
            all.iter()
                .find(|device| device.reference == reference)
                .map(|device| device.kind())
        };
        let roles: Vec<Role> = self
            .parts
            .iter()
            .map(|placed| {
                let panel = self
                    .footprint(&placed.footprint)
                    .is_some_and(|footprint| footprint.panel.is_some());
                match placed.key() {
                    Some(Key::Part(reference)) => match kind_of(reference) {
                        Some("led") if panel => Role::Lamp,
                        Some(_) if panel => Role::Control,
                        _ => Role::Part,
                    },
                    Some(Key::Port(name)) => {
                        match circuit.ports.iter().find(|port| port.name == name) {
                            Some(port) if port.kind == "input" => Role::In,
                            Some(port) if port.kind == "output" => Role::Out,
                            _ => Role::Low,
                        }
                    }
                    _ => Role::Low,
                }
            })
            .collect();

        // What is not locked is placed afresh, on the front and unturned.
        let mut stayed = 0;
        for placed in &mut self.parts {
            if placed.locked && placed.at.is_some() {
                stayed += 1;
            } else {
                placed.at = None;
                if !placed.locked {
                    placed.rot = 0;
                    placed.side = "front".to_owned();
                }
            }
        }
        let with_footprint: Vec<bool> = self
            .parts
            .iter()
            .map(|placed| self.footprint(&placed.footprint).is_some())
            .collect();
        let todo = |role: Role, board: &Board| -> Vec<usize> {
            (0..board.parts.len())
                .filter(|&index| {
                    roles[index] == role && with_footprint[index] && board.parts[index].at.is_none()
                })
                .collect()
        };

        // The board, or for one with no outline yet, room enough for
        // everything twice over, four across to three down.
        let area = self.extent().unwrap_or_else(|| {
            let needed: f64 = self
                .parts
                .iter()
                .filter_map(|placed| self.footprint(&placed.footprint))
                .map(|footprint| {
                    let [l, t, r, b] = footprint.courtyard;
                    f64::from(r - l + GAP) * f64::from(b - t + GAP)
                })
                .sum();
            let wide = ((needed * 2.4 * 4.0 / 3.0).sqrt() as i32).max(40_000) / 1000 * 1000;
            [0, 0, wide, wide * 3 / 4]
        });
        let [left, top, right, bottom] = area;
        let taken = self.rooms();
        let mut placer = Placer {
            board: self,
            area,
            taken,
        };

        // Controls, where they come through the face; lamps under them.
        let controls = todo(Role::Control, placer.board);
        let lamps = todo(Role::Lamp, placer.board);
        let holes = controls_across(right - left, controls.len());
        let lamp_holes = lamps_across(right - left, bottom - top, controls.len(), lamps.len());
        for (index, hole) in controls
            .iter()
            .zip(holes)
            .chain(lamps.iter().zip(lamp_holes))
        {
            let footprint = placer
                .board
                .footprint(&placer.board.parts[*index].footprint);
            let panel = footprint
                .and_then(|footprint| footprint.panel)
                .unwrap_or_default();
            // The board's back is towards the face, and so is a part
            // that comes through the face; one whose bush comes through
            // the board first is behind the board, on its front.
            let behind = footprint.is_some_and(Footprint::through_board);
            let placed = &mut placer.board.parts[*index];
            placed.side = if behind { "front" } else { "back" }.to_owned();
            placed.at = Some([0, 0]);
            // Where its shaft is from its own middle, as it lies there.
            let from = placer.board.parts[*index]
                .point([panel[0], panel[1]])
                .unwrap_or_default();
            placer.put(*index, [left + hole[0] - from[0], top + hole[1] - from[1]]);
        }

        // Pads for wires, at the edges.
        let yard = |board: &Board, index: usize| {
            board
                .footprint(&board.parts[index].footprint)
                .map_or([0; 4], |footprint| footprint.courtyard)
        };
        let ins = todo(Role::In, placer.board);
        let outs = todo(Role::Out, placer.board);
        let lows = todo(Role::Low, placer.board);
        for (side, indexes) in [(0, &ins), (1, &outs)] {
            for (order, index) in indexes.iter().enumerate() {
                let [l, _, r, _] = yard(placer.board, *index);
                let x = if side == 0 {
                    left + EDGE - l
                } else {
                    right - EDGE - r
                };
                let y = top + (bottom - top) * (order as i32 + 1) / (indexes.len() as i32 + 1);
                placer.put_near(*index, [x, snapped(y)], [0, GRID]);
            }
        }
        for (order, index) in lows.iter().enumerate() {
            let [_, _, _, b] = yard(placer.board, *index);
            let x = left + (right - left) * (order as i32 + 1) / (lows.len() as i32 + 1);
            placer.put_near(*index, [snapped(x), bottom - EDGE - b], [GRID, 0]);
        }

        // Everything else: in the order of the stages, and within a stage
        // as the schematic has it from the left.
        let stage_of = |reference: &str| {
            all.iter()
                .find(|device| device.reference == reference)
                .and_then(|device| device.components[0].stage.as_deref())
        };
        let mut parts = todo(Role::Part, placer.board);
        let key = |board: &Board, index: usize| {
            let reference = board.parts[index].reference.clone().unwrap_or_default();
            let device = all.iter().find(|device| device.reference == reference);
            let stage = device
                .and_then(|device| device.components[0].stage.as_deref())
                .and_then(|stage| circuit.stages.iter().position(|known| known.id == stage))
                .unwrap_or(usize::MAX);
            let drawn = device
                .and_then(|device| device.components[0].at)
                .unwrap_or([i32::MAX, i32::MAX]);
            (stage, drawn, reference)
        };
        parts.sort_by(|a, b| {
            let (a, b) = (key(placer.board, *a), key(placer.board, *b));
            (a.0, a.1)
                .cmp(&(b.0, b.1))
                .then_with(|| natural_order(&a.2, &b.2))
        });
        // A capacitor from a supply to ground goes straight after the
        // device of its own stage that is on that supply.
        let class = |net: &str| {
            circuit
                .nets
                .iter()
                .find(|known| known.name == net)
                .map_or("signal", |known| known.class.as_str())
        };
        let supply_of = |reference: &str| -> Option<String> {
            let device = all.iter().find(|device| device.reference == reference)?;
            if device.kind() != "capacitor" || device.components.len() != 1 {
                return None;
            }
            let nets: Vec<&str> = device.components[0]
                .pins
                .values()
                .filter_map(|net| net.as_deref())
                .collect();
            let supply = nets.iter().find(|net| class(net) == "supply")?;
            nets.iter()
                .any(|net| class(net) == "ground")
                .then(|| (*supply).to_owned())
        };
        let on_supply = |reference: &str, supply: &str| {
            all.iter()
                .find(|device| device.reference == reference)
                .is_some_and(|device| {
                    matches!(device.kind(), "opamp" | "triode" | "pentode")
                        && device.components.iter().any(|component| {
                            component
                                .pins
                                .values()
                                .any(|net| net.as_deref() == Some(supply))
                        })
                })
        };
        let references: Vec<String> = parts
            .iter()
            .map(|index| {
                placer.board.parts[*index]
                    .reference
                    .clone()
                    .unwrap_or_default()
            })
            .collect();
        let mut ordered: Vec<usize> = Vec::new();
        let mut after: Vec<(usize, usize)> = Vec::new();
        for (position, reference) in references.iter().enumerate() {
            let device = supply_of(reference).and_then(|supply| {
                references.iter().position(|other| {
                    on_supply(other, &supply) && stage_of(other) == stage_of(reference)
                })
            });
            match device {
                Some(device) => after.push((device, position)),
                None => ordered.push(position),
            }
        }
        for (device, position) in after {
            let at = ordered
                .iter()
                .position(|known| *known == device)
                .map_or(ordered.len(), |at| at + 1);
            ordered.insert(at, position);
        }
        let parts: Vec<usize> = ordered
            .into_iter()
            .map(|position| parts[position])
            .collect();

        // In columns from the left, each filled from the top.
        let mut column = left + EDGE;
        let mut down = top + EDGE;
        let mut widest = column;
        let mut homeless = Vec::new();
        for index in &parts {
            let [l, t, _, _] = yard(placer.board, *index);
            let (mut x, mut y, mut reach) = (column, down, widest);
            let found = loop {
                let fit = (0..)
                    .map(|n| y + n * GRID / 2)
                    .take_while(|y| *y < bottom - EDGE)
                    .map(|y| [snapped(x - l), snapped(y - t)])
                    .find(|at| placer.fits(*index, *at));
                if let Some(at) = fit {
                    break Some(at);
                }
                // The next column: beside the widest thing of this one, or
                // a step on if nothing is in it.
                x = if reach > x { reach + GAP } else { x + GRID };
                y = top + EDGE;
                reach = x;
                if x >= right - EDGE {
                    break None;
                }
            };
            match found {
                Some(at) => {
                    placer.put(*index, at);
                    let room = placer.taken.last().expect("just put").yard;
                    if x != column {
                        column = x;
                        widest = x;
                    }
                    widest = widest.max(room[2]);
                    down = room[3] + GAP;
                }
                None => homeless.push(*index),
            }
        }

        let named = |board: &Board, indexes: &[usize]| -> Vec<String> {
            indexes
                .iter()
                .filter_map(|index| board.parts[*index].key().map(|key| key.to_string()))
                .collect()
        };
        let mut changes = Vec::new();
        let board = &*placer.board;
        if !controls.is_empty() || !lamps.is_empty() {
            changes.push(format!(
                "{} on the back, where {} through the {}: {}",
                if controls.len() + lamps.len() == 1 {
                    "1 control is"
                } else {
                    "the controls and lamps are"
                },
                if controls.len() + lamps.len() == 1 {
                    "it comes"
                } else {
                    "they come"
                },
                board
                    .enclosure
                    .as_deref()
                    .map_or_else(|| "face".to_owned(), |name| format!("{name}'s face")),
                named(board, &controls)
                    .into_iter()
                    .chain(named(board, &lamps))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let edge: Vec<usize> = ins.iter().chain(&outs).chain(&lows).copied().collect();
        if !edge.is_empty() {
            changes.push(format!(
                "{} for wires at the edges: inputs at the left, outputs at the right, supplies \
                 and grounds along the bottom",
                if edge.len() == 1 {
                    "1 pad is".to_owned()
                } else {
                    format!("{} pads are", edge.len())
                }
            ));
        }
        let set = parts.len() - homeless.len();
        if set > 0 {
            changes.push(format!(
                "{set} part{} on the front in columns from the left, in the order of the stages",
                if set == 1 { " is" } else { "s are" }
            ));
        }
        if stayed > 0 {
            changes.push(format!(
                "{stayed} locked thing{} where {} was",
                if stayed == 1 { " stays" } else { "s stay" },
                if stayed == 1 { "it" } else { "each" }
            ));
        }
        if !homeless.is_empty() {
            changes.push(format!(
                "{} did not fit and {} no place: {}; the board is too small, or too much of it \
                 is kept free",
                if homeless.len() == 1 {
                    "1 part".to_owned()
                } else {
                    format!("{} parts", homeless.len())
                },
                if homeless.len() == 1 { "has" } else { "have" },
                named(board, &homeless).join(", ")
            ));
        }
        if self.outline.is_empty() {
            changes.push(format!(
                "the board has no outline yet: everything is set out in {} by {} mm from the \
                 corner",
                (right - left) / 1000,
                (bottom - top) / 1000
            ));
        }
        changes
    }
}
