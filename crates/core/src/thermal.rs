//! Heat on the board and in the box: a lumped network of the parts, the
//! copper about them, the air inside the enclosure, its walls and the
//! room, solved for the steady state and for warming up. No I/O.
//!
//! It starts from [`crate::heat`]: the watts are a run's, and a part's
//! own resistances are its record's. What is added here is where the
//! heat goes next: into the board's copper, into a heatsink that stands
//! inside the box or outside it, into a wall a device is fixed to, into
//! the air inside, through the walls and the vents into the room.
//!
//! It is a handful of resistances, not a field: every surface is at one
//! temperature, the air inside is at one temperature, and the films of
//! air are the round figures below. It can be checked by hand, and is
//! good to some 10 K at best. Every answer goes out with what it rests
//! on, and no temperature is given as exact.

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::fmt::Write as _;

use serde::Serialize;

use crate::board::Board;
use crate::circuit::{Circuit, natural_order};
use crate::enclosure::Enclosure;
use crate::heat::{HEADROOM, Heat, INTERFACE, Kept, degrees};
use crate::parts::Part;
use crate::results::eng;

/// What still air takes from an outside surface by convection, in watts
/// a square metre and kelvin. Radiation is added by the finish.
pub const FILM_OUTSIDE: f64 = 5.0;
/// What the air inside a closed box gives its walls.
pub const FILM_INSIDE: f64 = 5.0;
/// What a board's copper loses from a face, convection and radiation
/// together.
pub const FILM_BOARD: f64 = 10.0;
/// What a square metre of vent carries for each kelvin the air inside
/// is warmer, with half the vents taken as inlets and half as outlets.
pub const FILM_VENT: f64 = 100.0;
/// How far from a part its copper is counted, in millimetres: beyond
/// that, thin copper carries little.
pub const REACH: f64 = 10.0;
/// The share of a tube's heat that is taken to reach the chassis it
/// stands on; the rest goes to the room.
pub const TUBE_SHARE: f64 = 0.2;
/// The hottest a surface is to be where it can be touched, in degrees
/// Celsius: bare or coated metal, and what does not conduct. They are
/// near the thresholds for a touch of ten seconds, written from memory:
/// a product is held to its own standard.
pub const TOUCH_METAL: f64 = 55.0;
pub const TOUCH_OTHER: f64 = 70.0;
/// A part that dissipates less than this is not given a node of its own:
/// its heat goes into the air with the rest.
pub const OWN_NODE: f64 = 0.01;
const SIGMA: f64 = 5.670_374e-8;
/// The radius of the patch of wall a fixed device presses on, in metres.
const PATCH: f64 = 0.01;

/// One place that has a temperature.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    /// Watts put into it.
    pub power: f64,
    /// Joules a kelvin; 0 for what warms at once.
    pub capacity: f64,
    /// Its temperature, for one that is held at one.
    pub fixed: Option<f64>,
}

/// Nodes with thermal resistances between them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Network {
    pub nodes: Vec<Node>,
    /// Two nodes and the watts a kelvin between them.
    pub links: Vec<(usize, usize, f64)>,
}

impl Network {
    pub fn node(&mut self, name: &str, power: f64, capacity: f64) -> usize {
        self.nodes.push(Node {
            name: name.to_owned(),
            power,
            capacity,
            fixed: None,
        });
        self.nodes.len() - 1
    }

    /// A node held at a temperature: the room.
    pub fn fixed(&mut self, name: &str, temperature: f64) -> usize {
        self.nodes.push(Node {
            name: name.to_owned(),
            power: 0.0,
            capacity: 0.0,
            fixed: Some(temperature),
        });
        self.nodes.len() - 1
    }

    /// Joins two nodes through a resistance in kelvin a watt.
    pub fn link(&mut self, a: usize, b: usize, resistance: f64) {
        if a != b && resistance.is_finite() {
            self.links.push((a, b, 1.0 / resistance.max(1e-6)));
        }
    }

    /// Puts more watts into a node.
    pub fn heat(&mut self, node: usize, power: f64) {
        self.nodes[node].power += power;
    }

    /// The equations of the nodes that are not held: what multiplies
    /// their temperatures, and what stands on the other side.
    fn equations(&self) -> (Vec<usize>, Vec<Vec<f64>>, Vec<f64>) {
        let free: Vec<usize> = (0..self.nodes.len())
            .filter(|index| self.nodes[*index].fixed.is_none())
            .collect();
        let row_of: BTreeMap<usize, usize> = free
            .iter()
            .enumerate()
            .map(|(row, node)| (*node, row))
            .collect();
        let mut matrix = vec![vec![0.0; free.len()]; free.len()];
        let mut right: Vec<f64> = free.iter().map(|node| self.nodes[*node].power).collect();
        for (a, b, conductance) in &self.links {
            for (one, other) in [(a, b), (b, a)] {
                let Some(&row) = row_of.get(one) else {
                    continue;
                };
                matrix[row][row] += conductance;
                match (row_of.get(other), self.nodes[*other].fixed) {
                    (Some(&column), _) => matrix[row][column] -= conductance,
                    (None, Some(held)) => right[row] += conductance * held,
                    (None, None) => {}
                }
            }
        }
        (free, matrix, right)
    }

    /// Every node's temperature once nothing changes any more. None if a
    /// node with heat in it has no way to the room.
    pub fn steady(&self) -> Option<Vec<f64>> {
        let (free, matrix, right) = self.equations();
        let solved = solve(matrix, right)?;
        let mut all: Vec<f64> = self
            .nodes
            .iter()
            .map(|node| node.fixed.unwrap_or(0.0))
            .collect();
        for (node, temperature) in free.into_iter().zip(solved) {
            all[node] = temperature;
        }
        Some(all)
    }

    /// Every node's temperature at each of `steps` equal steps of time,
    /// in seconds, starting with everything at `from`. Each step is
    /// taken backwards, so that a node with no capacity follows at once
    /// and no step is too long to be stable.
    pub fn warming(&self, from: f64, seconds: f64, steps: usize) -> Option<Vec<Vec<f64>>> {
        let (free, matrix, right) = self.equations();
        let step = seconds / steps.max(1) as f64;
        let mut now: Vec<f64> = self
            .nodes
            .iter()
            .map(|node| node.fixed.unwrap_or(from))
            .collect();
        let mut all = Vec::with_capacity(steps);
        for _ in 0..steps {
            let mut stepped = matrix.clone();
            let mut side = right.clone();
            for (row, node) in free.iter().enumerate() {
                let held = self.nodes[*node].capacity / step;
                stepped[row][row] += held;
                side[row] += held * now[*node];
            }
            let solved = solve(stepped, side)?;
            for (node, temperature) in free.iter().zip(solved) {
                now[*node] = temperature;
            }
            all.push(now.clone());
        }
        Some(all)
    }
}

/// Solves a set of linear equations by elimination, taking the largest
/// pivot each time. None if they do not settle one answer.
fn solve(mut matrix: Vec<Vec<f64>>, mut right: Vec<f64>) -> Option<Vec<f64>> {
    let size = right.len();
    for column in 0..size {
        let pivot = (column..size).max_by(|a, b| {
            matrix[*a][column]
                .abs()
                .total_cmp(&matrix[*b][column].abs())
        })?;
        if matrix[pivot][column].abs() < 1e-12 {
            return None;
        }
        matrix.swap(column, pivot);
        right.swap(column, pivot);
        for row in column + 1..size {
            let factor = matrix[row][column] / matrix[column][column];
            if factor != 0.0 {
                let (above, below) = matrix.split_at_mut(row);
                for (cell, pivot) in below[0][column..].iter_mut().zip(&above[column][column..]) {
                    *cell -= factor * pivot;
                }
                right[row] -= factor * right[column];
            }
        }
    }
    let mut solved = vec![0.0; size];
    for row in (0..size).rev() {
        let rest: f64 = (row + 1..size)
            .map(|across| matrix[row][across] * solved[across])
            .sum();
        solved[row] = (right[row] - rest) / matrix[row][row];
    }
    solved
        .iter()
        .all(|value| value.is_finite())
        .then_some(solved)
}

/// The copper about a part.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Copper {
    /// Square millimetres of its nets' copper within [`REACH`] of it, on
    /// the two outer faces together, its own pads left out.
    pub area: f64,
    /// The vias of its nets within that reach.
    pub vias: usize,
}

fn to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dy * dy;
    let along = if length > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - along * dx).hypot(p[1] - a[1] - along * dy)
}

fn inside(p: [f64; 2], outline: &[[f64; 2]]) -> bool {
    let mut within = false;
    for (index, a) in outline.iter().enumerate() {
        let b = outline[(index + 1) % outline.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            within = !within;
        }
    }
    within
}

/// The copper about each of these devices: tracks and pours of the nets
/// its pads are on, on a face its pads are on or one a plated hole near
/// it joins to that. Copper that two of them reach is shared between
/// them. It is counted on a grid of half a millimetre.
pub fn copper_near(
    board: &Board,
    circuit: &Circuit,
    catalogue: &[Part],
    devices: &[&str],
) -> BTreeMap<String, Copper> {
    let mm = |point: [i32; 2]| [f64::from(point[0]) / 1000.0, f64::from(point[1]) / 1000.0];
    let pads = board.pads(circuit, catalogue);
    /// A pad: place, radius, net, whether plated through, side.
    type Pad<'a> = ([f64; 2], f64, Option<&'a str>, bool, &'a str);
    struct Near<'a> {
        device: &'a str,
        middle: [f64; 2],
        pads: Vec<Pad<'a>>,
    }
    let mut near: Vec<Near<'_>> = Vec::new();
    for device in devices {
        let own: Vec<_> = pads
            .iter()
            .filter(|pad| pad.of == *device)
            .map(|pad| {
                (
                    mm(pad.at),
                    f64::from(pad.size[0].max(pad.size[1])) / 2000.0,
                    pad.net.as_deref(),
                    pad.drill > 0,
                    pad.side.as_str(),
                )
            })
            .collect();
        if own.is_empty() {
            continue;
        }
        let count = own.len() as f64;
        let middle = [
            own.iter().map(|pad| pad.0[0]).sum::<f64>() / count,
            own.iter().map(|pad| pad.0[1]).sum::<f64>() / count,
        ];
        near.push(Near {
            device,
            middle,
            pads: own,
        });
    }
    let apart = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let tracks: Vec<(&str, &str, f64, Vec<[f64; 2]>)> = board
        .tracks
        .iter()
        .map(|track| {
            (
                track.net.as_str(),
                track.layer.as_str(),
                f64::from(track.width) / 2000.0,
                track.points.iter().map(|point| mm(*point)).collect(),
            )
        })
        .collect();
    let zones: Vec<(&str, &str, Vec<[f64; 2]>)> = board
        .zones
        .iter()
        .map(|zone| {
            (
                zone.net.as_str(),
                zone.layer.as_str(),
                zone.outline.iter().map(|point| mm(*point)).collect(),
            )
        })
        .collect();
    let mut found = BTreeMap::new();
    const STEP: f64 = 0.5;
    for one in &near {
        let mut nets: Vec<&str> = one.pads.iter().filter_map(|pad| pad.2).collect();
        nets.sort_unstable();
        nets.dedup();
        let vias = board
            .vias
            .iter()
            .filter(|via| nets.contains(&via.net.as_str()))
            .filter(|via| apart(mm(via.at), one.middle) <= REACH)
            .count();
        // Whether a net's copper on a face is joined to the part.
        let joined = |net: &str, face: &str| {
            one.pads
                .iter()
                .any(|pad| pad.2 == Some(net) && (pad.3 || pad.4 == face))
                || board
                    .vias
                    .iter()
                    .any(|via| via.net == net && apart(mm(via.at), one.middle) <= REACH)
                || pads.iter().any(|pad| {
                    pad.drill > 0
                        && pad.net.as_deref() == Some(net)
                        && apart(mm(pad.at), one.middle) <= REACH
                })
        };
        let mut area = 0.0;
        let cells = (REACH / STEP) as i32;
        for face in ["front", "back"] {
            let on: Vec<&str> = nets
                .iter()
                .copied()
                .filter(|net| joined(net, face))
                .collect();
            if on.is_empty() {
                continue;
            }
            for down in -cells..cells {
                for across in -cells..cells {
                    let p = [
                        one.middle[0] + (f64::from(across) + 0.5) * STEP,
                        one.middle[1] + (f64::from(down) + 0.5) * STEP,
                    ];
                    if apart(p, one.middle) > REACH
                        || one.pads.iter().any(|pad| apart(p, pad.0) <= pad.1)
                    {
                        continue;
                    }
                    let covered = on.iter().find(|net| {
                        tracks.iter().any(|(of, layer, half, points)| {
                            of == *net
                                && *layer == face
                                && points
                                    .windows(2)
                                    .any(|pair| to_segment(p, pair[0], pair[1]) <= *half)
                        }) || zones.iter().any(|(of, layer, outline)| {
                            of == *net && *layer == face && inside(p, outline)
                        })
                    });
                    if let Some(net) = covered {
                        let sharing = near
                            .iter()
                            .filter(|other| {
                                apart(p, other.middle) <= REACH
                                    && other.pads.iter().any(|pad| pad.2 == Some(*net))
                            })
                            .count()
                            .max(1);
                        area += STEP * STEP / sharing as f64;
                    }
                }
            }
        }
        found.insert(one.device.to_owned(), Copper { area, vias });
    }
    found
}

/// One device in the network.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartWarm {
    #[serde(rename = "ref")]
    pub reference: String,
    pub power: f64,
    /// Its junction's temperature, or its body's where its record gives
    /// only a power rating; none where its record says too little.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// The hottest it may be.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    /// Where its heat goes: `the air inside`, `the heatsink main`.
    pub into: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copper: Option<Copper>,
    /// `fine`, `warm`, `over` or `unknown`.
    pub state: &'static str,
    pub text: String,
}

/// A heatsink in the network.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SinkWarm {
    pub name: String,
    /// None where its resistance to the air is not said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// Where it gives its heat: `the air inside`, `the room`.
    pub into: String,
}

/// What the vents of a box carry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct VentsWarm {
    /// Their open area, in cm².
    pub area: f64,
    /// The watts they take from the air inside to the room.
    pub power: f64,
}

/// The box.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BoxWarm {
    /// What it is, in words.
    pub about: String,
    /// The watts that end up in the air inside or in its walls.
    pub power: f64,
    /// The air inside.
    pub air: f64,
    /// Its outside surface.
    pub surface: f64,
    /// The hottest the surface is to be where it is touched.
    pub touch: f64,
    /// `fine`, `warm` or `over`.
    pub state: &'static str,
    /// What its vents carry, where it has any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vents: Option<VentsWarm>,
    /// How many minutes until the surface has nine tenths of its rise;
    /// none where the material's record does not say its heat capacity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warm_after: Option<f64>,
    /// The surface's temperature as it warms: minutes and degrees.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warming: Vec<[f64; 2]>,
}

/// Heat on the board and in the box.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Thermal {
    pub ambient: f64,
    /// What the whole circuit dissipates.
    pub total: f64,
    #[serde(rename = "box", skip_serializing_if = "Option::is_none")]
    pub enclosure: Option<BoxWarm>,
    /// Why the box has no answer, where there is a box and none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_box: Option<String>,
    /// The devices with a node of their own, the warmest first.
    pub parts: Vec<PartWarm>,
    /// The heatsinks.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sinks: Vec<SinkWarm>,
    pub assumptions: Vec<String>,
}

/// A share as it is said: `a fifth`.
fn share(of: f64) -> String {
    match (1.0 / of).round() as u32 {
        2 => "half".to_owned(),
        3 => "a third".to_owned(),
        4 => "a quarter".to_owned(),
        5 => "a fifth".to_owned(),
        10 => "a tenth".to_owned(),
        _ => format!("{:.0} %", of * 100.0),
    }
}

fn state_of(temperature: Option<f64>, limit: Option<f64>) -> &'static str {
    match (temperature, limit) {
        (Some(temperature), Some(limit)) if temperature > limit => "over",
        (Some(temperature), Some(limit)) if temperature > limit - HEADROOM => "warm",
        (Some(_), Some(_)) => "fine",
        _ => "unknown",
    }
}

/// Where a tube that stands on the chassis is said to put its heat.
const OUTSIDE: &str = "the room, standing on the chassis outside it";

/// Where a device's heat goes first.
enum Home {
    Air,
    Sink(usize, String),
    Wall(f64),
    /// A tube through a panel: it stands outside.
    Outside,
}

/// Heat on the board and in the box, from the heat of the parts
/// ([`crate::heat::derive`]), what the project keeps, its board and its
/// enclosure. None where the project has neither a board nor a box:
/// there is then nothing to add to the parts alone.
pub fn derive(
    circuit: &Circuit,
    catalogue: &[Part],
    heat: &Heat,
    kept: &Kept,
    board: Option<&Board>,
    enclosure: Option<&Enclosure>,
) -> Option<Thermal> {
    let enclosure = enclosure.filter(|enclosure| enclosure.shape.is_some());
    if board.is_none() && enclosure.is_none() {
        return None;
    }
    let ambient = heat.ambient;
    let mut assumptions = vec![
        format!("the room's air is at {}, and still", degrees(ambient)),
        "it is a network of a few thermal resistances: each surface and the air inside are each \
         at one temperature. Take it as good to some 10 K, and a hot spot as hotter than it says"
            .to_owned(),
    ];
    let mut network = Network::default();
    let room = network.fixed("the room", ambient);

    // The box: its walls as one node, the air inside as another.
    let mut no_box = None;
    let mut walls: Option<(usize, usize, f64, f64, &Part)> = None;
    // The open area of the vents, in m², where the box has any.
    let mut vented = 0.0;
    if let Some(enclosure) = enclosure {
        let material = enclosure.material_of(catalogue);
        let conductivity = material.and_then(|material| material.number("thermal_conductivity"));
        match (material, conductivity, enclosure.area(), enclosure.volume()) {
            (Some(material), Some(conductivity), Some(area), Some(volume)) => {
                let thick = f64::from(enclosure.shape.as_ref().map_or(0, |s| s.thickness())) / 1e6;
                let finish = enclosure.finish.as_deref().unwrap_or("bare");
                let emissivity = material.number(match finish {
                    "bare" => "emissivity_bare",
                    "anodised" => "emissivity_anodised",
                    _ => "emissivity_painted",
                });
                // Radiation as a film: 4 e sigma T^3, a little above the
                // room's temperature.
                let radiated =
                    emissivity.map_or(0.0, |e| 4.0 * e * SIGMA * (ambient + 273.15 + 10.0).powi(3));
                match emissivity {
                    Some(e) => assumptions.push(format!(
                        "the outside loses {FILM_OUTSIDE} W/m²K to still air and, {finish}, \
                         radiates with an emissivity of {e}: {:.1} W/m²K more",
                        radiated
                    )),
                    None => assumptions.push(format!(
                        "{}'s record states no emissivity for a {finish} surface: no radiation \
                         is counted, and the box is cooler than this says",
                        material.id
                    )),
                }
                let grams = enclosure.grams(material);
                let capacity = match (grams, material.number("specific_heat")) {
                    (Some(grams), Some(specific)) => grams / 1000.0 * specific,
                    _ => 0.0,
                };
                let wall = network.node("the enclosure's walls", 0.0, capacity);
                network.link(wall, room, 1.0 / ((FILM_OUTSIDE + radiated) * area));
                let air = network.node("the air inside", 0.0, volume * 1.2 * 1005.0);
                network.link(
                    air,
                    wall,
                    1.0 / (FILM_INSIDE * area) + thick / (conductivity * area),
                );
                assumptions.push(format!(
                    "the air inside gives the walls {FILM_INSIDE} W/m²K over {:.0} cm², and the \
                     heat crosses {} of {}",
                    area * 1e4,
                    crate::board::said((thick * 1e6) as i32),
                    material.id
                ));
                let vents = enclosure.vents();
                if vents > 0.0 {
                    vented = vents;
                    network.link(air, room, 1.0 / (FILM_VENT * vents / 2.0));
                    assumptions.push(format!(
                        "{:.1} cm² of vents, half taken as inlets low down and half as outlets \
                         high up, carrying {FILM_VENT} W/m²K: holes all at one height carry far \
                         less",
                        vents * 1e4
                    ));
                }
                if !enclosure
                    .shape
                    .as_ref()
                    .is_some_and(|shape| shape.panels().contains(&"bottom"))
                {
                    assumptions.push(
                        "the chassis is open underneath: the warm air is taken to stay under its \
                         top, and no flow through the opening is counted"
                            .to_owned(),
                    );
                }
                walls = Some((wall, air, conductivity, thick, material));
            }
            (None, ..) => {
                no_box = Some(
                    "the box is of no material yet, so how warm it gets is not found: the parts \
                     are taken to stand in the room's air"
                        .to_owned(),
                );
            }
            (Some(material), None, ..) => {
                no_box = Some(format!(
                    "{}'s record states no `thermal_conductivity`, so how warm the box gets is \
                     not found: the parts are taken to stand in the room's air",
                    material.id
                ));
            }
            _ => no_box = Some("the box has no known size".to_owned()),
        }
    }
    let air = walls.map_or(room, |(_, air, ..)| air);
    let air_said = if walls.is_some() {
        "the air inside"
    } else {
        "the room's air"
    };

    // The heatsinks.
    let mut sinks: BTreeMap<&str, Option<usize>> = BTreeMap::new();
    let mut sinks_into: Vec<(&str, Option<usize>, &str)> = Vec::new();
    for sink in &kept.sinks {
        let rth = heat
            .sinks
            .iter()
            .find(|known| known.name == sink.name)
            .and_then(|known| known.rth);
        let node = rth.map(|rth| {
            let node = network.node(&format!("the heatsink {}", sink.name), 0.0, 0.0);
            let into = if sink.outside || walls.is_none() {
                room
            } else {
                air
            };
            network.link(node, into, rth);
            node
        });
        sinks.insert(&sink.name, node);
        sinks_into.push((
            &sink.name,
            node,
            if sink.outside || walls.is_none() {
                "the room"
            } else {
                "the air inside"
            },
        ));
    }
    if walls.is_some() && kept.sinks.iter().any(|sink| !sink.outside) {
        assumptions.push(
            "a heatsink is taken to stand inside the box, warming its air, unless it is said to \
             be outside"
                .to_owned(),
        );
    }

    // The copper about the parts that are worth a node.
    let hot: Vec<&str> = heat
        .parts
        .iter()
        .filter(|part| part.power >= OWN_NODE)
        .map(|part| part.reference.as_str())
        .collect();
    let copper = board.map_or_else(BTreeMap::new, |board| {
        copper_near(board, circuit, catalogue, &hot)
    });
    if copper.values().any(|copper| copper.area > 0.0) {
        assumptions.push(format!(
            "a part's copper is what its nets have within {REACH} mm of it on the outer faces, \
             losing {FILM_BOARD} W/m²K: a part's own figure already has its pads"
        ));
    }

    struct Placed {
        reference: String,
        power: f64,
        node: Option<usize>,
        limit: Option<f64>,
        into: String,
        copper: Option<Copper>,
        why: Option<String>,
    }
    let mut placed: Vec<Placed> = Vec::new();
    let mut counted = 0.0;
    let mut outside = 0.0;
    let mut tubes = false;
    for part in heat.parts.iter().filter(|part| part.power >= OWN_NODE) {
        counted += part.power;
        let record = catalogue
            .iter()
            .find(|known| !part.part.is_empty() && known.id.eq_ignore_ascii_case(&part.part));
        let number = |name: &str| record.and_then(|record| record.number(name));
        let (tj_max, rth_jc, rth_ja) = (number("tj_max"), number("rth_jc"), number("rth_ja"));
        let through_panel = enclosure.is_some_and(|enclosure| {
            enclosure
                .items
                .iter()
                .any(|item| item.what == part.reference && item.kind.starts_with("tube"))
        });
        let home = if through_panel && walls.is_some() {
            Home::Outside
        } else if let Some(name) = &part.sink {
            match sinks.get(name.as_str()).copied().flatten() {
                Some(node) => Home::Sink(node, name.clone()),
                None => Home::Air,
            }
        } else if let (true, Some((_, _, conductivity, thick, _))) =
            (kept.fixed.contains(&part.reference), walls)
        {
            // Through its washer, then outwards through the wall from
            // the patch it presses on.
            let reach = enclosure
                .and_then(Enclosure::area)
                .map_or(0.05, |area| (area / PI).sqrt())
                .max(2.0 * PATCH);
            Home::Wall(INTERFACE + (reach / PATCH).ln() / (2.0 * PI * conductivity * thick))
        } else {
            Home::Air
        };
        let own = copper.get(&part.reference).copied();
        let mut one = Placed {
            reference: part.reference.clone(),
            power: part.power,
            node: None,
            limit: tj_max.or_else(|| number("temp_max")),
            into: air_said.to_owned(),
            copper: own.filter(|copper| copper.area > 0.0 || copper.vias > 0),
            why: None,
        };
        let no_figure = |name: &str| match record {
            Some(record) => format!("{}'s record states no `{name}`", record.id),
            None => "no part is chosen for it".to_owned(),
        };
        match home {
            Home::Outside => {
                let (wall, ..) = walls.expect("there are walls");
                network.heat(wall, TUBE_SHARE * part.power);
                outside += (1.0 - TUBE_SHARE) * part.power;
                tubes = true;
                one.into = OUTSIDE.to_owned();
                one.limit = None;
                one.copper = None;
            }
            Home::Sink(node, name) if rth_jc.is_none() => {
                // Its heat goes where it is fixed; its own temperature
                // is not known.
                network.heat(node, part.power);
                one.into = format!("the heatsink {name}");
                one.copper = None;
                one.why = Some(no_figure("rth_jc"));
            }
            Home::Wall(_) if rth_jc.is_none() => {
                network.heat(walls.expect("there are walls").0, part.power);
                one.into = "the enclosure's wall".to_owned();
                one.copper = None;
                one.why = Some(no_figure("rth_jc"));
            }
            Home::Sink(to, name) => {
                let junction = network.node(&part.reference, part.power, 0.0);
                let interface = kept
                    .sinks
                    .iter()
                    .find(|sink| sink.name == name)
                    .and_then(|sink| sink.interface)
                    .unwrap_or(INTERFACE);
                network.link(junction, to, rth_jc.unwrap_or(0.0) + interface);
                one.node = Some(junction);
                one.into = format!("the heatsink {name}");
                one.copper = None;
            }
            Home::Wall(to_wall) => {
                let junction = network.node(&part.reference, part.power, 0.0);
                network.link(
                    junction,
                    walls.expect("there are walls").0,
                    rth_jc.unwrap_or(0.0) + to_wall,
                );
                one.node = Some(junction);
                one.into = "the enclosure's wall".to_owned();
                one.copper = None;
            }
            Home::Air => {
                // What its record gives from itself to the air about it.
                let rating = number("power");
                let by_rating = match (rating, number("temp_max"), number("derate_above")) {
                    (Some(rating), Some(most), Some(above)) if rating > 0.0 && most > above => {
                        Some((most - above) / rating)
                    }
                    _ => None,
                };
                match (rth_ja, by_rating) {
                    (Some(rth_ja), _) => {
                        let junction = network.node(&part.reference, part.power, 0.0);
                        let inner = rth_jc.filter(|rth_jc| *rth_jc < rth_ja).unwrap_or(0.0);
                        // The case, where the copper takes its share.
                        let case = if inner > 0.0 {
                            let case = network.node(&format!("{} case", part.reference), 0.0, 0.0);
                            network.link(junction, case, inner);
                            case
                        } else {
                            junction
                        };
                        network.link(case, air, rth_ja - inner);
                        if let Some(copper) = one.copper.filter(|copper| copper.area > 0.0) {
                            network.link(case, air, 1.0 / (FILM_BOARD * copper.area * 1e-6));
                        }
                        one.node = Some(junction);
                    }
                    (None, Some(to_air)) => {
                        let body = network.node(&part.reference, part.power, 0.0);
                        network.link(body, air, to_air);
                        if let Some(copper) = one.copper.filter(|copper| copper.area > 0.0) {
                            network.link(body, air, 1.0 / (FILM_BOARD * copper.area * 1e-6));
                        }
                        one.node = Some(body);
                    }
                    (None, None) => {
                        network.heat(air, part.power);
                        one.why = Some(match record {
                            Some(record) => format!(
                                "{}'s record states neither `rth_ja` nor a `power` with \
                                 `temp_max` and `derate_above`",
                                record.id
                            ),
                            None => "no part is chosen for it".to_owned(),
                        });
                    }
                }
            }
        }
        placed.push(one);
    }
    // Everything else warms the air together.
    let rest = (heat.total - counted).max(0.0);
    network.heat(air, rest);
    if tubes {
        assumptions.push(format!(
            "a tube through a panel stands outside the box: {} of its heat is taken to reach the \
             chassis, and the rest goes to the room. A heater's power is counted only where the \
             circuit wires the heater",
            share(TUBE_SHARE)
        ));
    }
    assumptions.push(
        "only what the circuit's parts dissipate is counted: a mains transformer, a rectifier or \
         a regulator that is not in the schematic warms the box too"
            .to_owned(),
    );
    if !heat.under_signal {
        assumptions.push(
            "only the circuit at rest was looked at: with signal it is warmer than this".to_owned(),
        );
    }

    let solved = network.steady();
    let at = |node: Option<usize>| -> Option<f64> { Some(solved.as_ref()?[node?]) };
    let mut parts: Vec<PartWarm> = placed
        .into_iter()
        .map(|one| {
            let temperature = at(one.node);
            let state = if one.into == OUTSIDE {
                "fine"
            } else {
                state_of(temperature, one.limit)
            };
            let mut text = format!("{} puts {}", one.reference, eng(one.power, "W"));
            let _ = write!(text, " into {}", one.into);
            match (temperature, one.limit) {
                (Some(temperature), Some(limit)) => {
                    let _ = write!(
                        text,
                        " and is at {}, of {} at most",
                        degrees(temperature),
                        degrees(limit)
                    );
                }
                (Some(temperature), None) => {
                    let _ = write!(
                        text,
                        " and is at {}; its record states no limit",
                        degrees(temperature)
                    );
                }
                (None, _) => {
                    if let Some(why) = &one.why {
                        let _ = write!(text, "; how warm it gets is not found: {why}");
                    }
                }
            }
            if let Some(copper) = one.copper {
                let _ = write!(text, "; {:.0} mm² of copper about it", copper.area);
                if copper.vias > 0 {
                    let _ = write!(text, " and {} vias", copper.vias);
                }
            }
            PartWarm {
                reference: one.reference,
                power: one.power,
                temperature,
                limit: one.limit,
                into: one.into,
                copper: one.copper,
                state,
                text,
            }
        })
        .collect();
    parts.sort_by(|a, b| {
        b.temperature
            .unwrap_or(f64::MIN)
            .total_cmp(&a.temperature.unwrap_or(f64::MIN))
            .then_with(|| natural_order(&a.reference, &b.reference))
    });

    let mut boxed = None;
    if let (Some((wall, air, _, _, material)), Some(solved), Some(enclosure)) =
        (walls, solved.as_ref(), enclosure)
    {
        let metal = material
            .params
            .get("conducts")
            .is_some_and(|text| text.eq_ignore_ascii_case("yes"));
        let touch = if metal { TOUCH_METAL } else { TOUCH_OTHER };
        let surface = solved[wall];
        let state = if surface > touch {
            "over"
        } else if surface > touch - 10.0 {
            "warm"
        } else {
            "fine"
        };
        assumptions.push(format!(
            "a surface that can be touched is to stay under {}: it is {} for metal and {} for \
             what does not conduct, near the thresholds for a touch of ten seconds. A product is \
             held to its own standard",
            degrees(touch),
            degrees(TOUCH_METAL),
            degrees(TOUCH_OTHER)
        ));
        // Warming up: until the walls have nine tenths of their rise.
        let (mut warm_after, mut warming) = (None, Vec::new());
        let capacity = network.nodes[wall].capacity;
        let rise = surface - ambient;
        if capacity > 0.0 && rise > 0.05 {
            let to_room: f64 = network
                .links
                .iter()
                .filter(|(a, b, _)| (*a == wall && *b == room) || (*a == room && *b == wall))
                .map(|(_, _, conductance)| conductance)
                .sum();
            let span = 6.0 * capacity / to_room.max(1e-9);
            let steps = 240;
            if let Some(run) = network.warming(ambient, span, steps) {
                for (step, all) in run.iter().enumerate() {
                    let minutes = span * (step + 1) as f64 / steps as f64 / 60.0;
                    if warm_after.is_none() && all[wall] - ambient >= 0.9 * rise {
                        warm_after = Some(minutes);
                    }
                    if (step + 1) % 20 == 0 {
                        warming.push([minutes, all[wall]]);
                    }
                }
            }
        } else if capacity == 0.0 {
            assumptions.push(format!(
                "{}'s record states no `specific_heat` with its `density`: how long the box \
                 takes to warm is not found",
                material.id
            ));
        }
        boxed = Some(BoxWarm {
            about: format!(
                "{}{}",
                material.id,
                enclosure
                    .finish
                    .as_ref()
                    .map_or_else(String::new, |finish| format!(", {finish}"))
            ),
            power: heat.total - outside,
            air: solved[air],
            surface,
            touch,
            state,
            vents: (vented > 0.0).then(|| VentsWarm {
                area: vented * 1e4,
                power: FILM_VENT * vented / 2.0 * (solved[air] - ambient),
            }),
            warm_after,
            warming,
        });
    }
    if solved.is_none() {
        no_box = Some("the network has a part with no way for its heat to leave".to_owned());
    }
    let sinks = sinks_into
        .into_iter()
        .map(|(name, node, into)| SinkWarm {
            name: name.to_owned(),
            temperature: at(node),
            into: into.to_owned(),
        })
        .collect();
    Some(Thermal {
        ambient,
        total: heat.total,
        enclosure: boxed,
        no_box,
        parts,
        sinks,
        assumptions,
    })
}

impl Thermal {
    /// Whether a part or the surface is too hot.
    pub fn over(&self) -> bool {
        self.parts.iter().any(|part| part.state == "over")
            || self
                .enclosure
                .as_ref()
                .is_some_and(|enclosure| enclosure.state == "over")
    }

    /// As a command and a tool say it.
    pub fn text(&self) -> String {
        let mut text = String::new();
        match &self.enclosure {
            Some(enclosure) => {
                let _ = writeln!(
                    text,
                    "in the box ({}): {} of {} ends up inside it or in its walls",
                    enclosure.about,
                    eng(enclosure.power, "W"),
                    eng(self.total, "W")
                );
                let _ = writeln!(
                    text,
                    "{:<8}the air inside is at {}",
                    "",
                    degrees(enclosure.air)
                );
                let _ = writeln!(
                    text,
                    "{:<8}the outside is at {}{}",
                    enclosure.state,
                    degrees(enclosure.surface),
                    match enclosure.state {
                        "over" => format!(
                            ": too hot to touch, which is {} at most",
                            degrees(enclosure.touch)
                        ),
                        "warm" => format!(
                            ": within 10 K of what can be touched, {}",
                            degrees(enclosure.touch)
                        ),
                        _ => String::new(),
                    }
                );
                if let Some(minutes) = enclosure.warm_after {
                    let _ = writeln!(
                        text,
                        "{:<8}it has nine tenths of that rise after about {} minutes",
                        "",
                        if minutes < 10.0 {
                            format!("{minutes:.0}")
                        } else {
                            format!("{:.0}", (minutes / 5.0).round() * 5.0)
                        }
                    );
                }
            }
            None => {
                if let Some(why) = &self.no_box {
                    let _ = writeln!(text, "in the box: {why}");
                } else {
                    text.push_str("on the board, in the room's air:\n");
                }
            }
        }
        for part in &self.parts {
            let _ = writeln!(text, "{:<8}{}", part.state, part.text);
        }
        text.push_str("resting on:\n");
        for assumption in &self.assumptions {
            let _ = writeln!(text, "  {assumption}");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three nodes, solved by hand. A junction with 2 W in it, 3 K/W to
    /// its case; the case 10 K/W to the air inside and 40 K/W straight
    /// to the room; the air inside 5 K/W to the room, at 25 °C.
    ///
    /// From the case, the way through the air is 10 + 5 = 15 K/W, beside
    /// 40 K/W: together 15 * 40 / 55 = 10.909 K/W. So the case is at
    /// 25 + 2 * 10.909 = 46.818 °C and the junction 2 * 3 = 6 K above
    /// it, 52.818 °C. Of the 21.818 K on the case, the way through the
    /// air carries 21.818 / 15 = 1.4545 W, which lifts the air by
    /// 1.4545 * 5 = 7.273 K, to 32.273 °C.
    #[test]
    fn three_nodes_are_as_solved_by_hand() {
        let mut network = Network::default();
        let room = network.fixed("room", 25.0);
        let junction = network.node("junction", 2.0, 0.0);
        let case = network.node("case", 0.0, 0.0);
        let air = network.node("air", 0.0, 0.0);
        network.link(junction, case, 3.0);
        network.link(case, air, 10.0);
        network.link(case, room, 40.0);
        network.link(air, room, 5.0);
        let solved = network.steady().unwrap();
        for (node, expected) in [
            (junction, 52.818),
            (case, 46.818),
            (air, 32.273),
            (room, 25.0),
        ] {
            assert!(
                (solved[node] - expected).abs() < 0.001,
                "{}: {} for {expected}",
                network.nodes[node].name,
                solved[node]
            );
        }
        // What goes in comes out: the watts into the room are the 2 W.
        let out = (solved[case] - 25.0) / 40.0 + (solved[air] - 25.0) / 5.0;
        assert!((out - 2.0).abs() < 1e-9, "{out}");
    }

    /// One mass on one resistance warms as 1 - e^(-t/RC): 100 J/K on
    /// 2 K/W with 5 W is 10 K in the end, with a time constant of 200 s.
    #[test]
    fn a_mass_warms_with_its_time_constant() {
        let mut network = Network::default();
        let room = network.fixed("room", 20.0);
        let mass = network.node("mass", 5.0, 100.0);
        network.link(mass, room, 2.0);
        assert!((network.steady().unwrap()[mass] - 30.0).abs() < 1e-9);
        let run = network.warming(20.0, 1000.0, 2000).unwrap();
        for (seconds, share) in [(200.0_f64, 0.632_12), (600.0, 0.950_21)] {
            let step = (seconds / 0.5) as usize - 1;
            let got = (run[step][mass] - 20.0) / 10.0;
            // Stepping backwards half a second at a time lags a little.
            assert!(
                (got - share).abs() < 0.002,
                "{got} for {share} at {seconds} s"
            );
        }
        assert!(run.last().unwrap()[mass] < 30.0);
    }

    #[test]
    fn heat_with_no_way_out_has_no_answer() {
        let mut network = Network::default();
        let _room = network.fixed("room", 20.0);
        let _lost = network.node("lost", 1.0, 0.0);
        assert_eq!(network.steady(), None);
    }
}
