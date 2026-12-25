//! Placing by relation: beside, above or below another component, turned
//! so that a pin faces a way. And each component's footprint: the room
//! its symbol, its labels and what is drawn at its pins take.

use std::collections::BTreeMap;

use super::{Box4, NOTHING, join};
use crate::circuit::Circuit;
use crate::scene::Scene;

/// How far apart footprints are measured: more than any footprint is wide.
const APART: i32 = 400;

/// A pin of a footprint, relative to the component's origin.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FootPin {
    pub pin: String,
    pub net: String,
    pub at: [f64; 2],
    pub facing: [f64; 2],
}

/// The room a component takes, relative to its origin.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Foot {
    /// Symbol, labels, and the name or symbol of a net at every pin.
    pub all: Box4,
    pub pins: Vec<FootPin>,
}

/// The footprint of every component as it would be turned: `turned`
/// gives the rotation and mirroring of those that differ from the file.
pub(crate) fn feet(
    circuit: &Circuit,
    turned: &BTreeMap<String, (u16, bool)>,
) -> BTreeMap<String, Foot> {
    let mut apart = circuit.clone();
    apart.ports.clear();
    apart.probes.clear();
    for net in &mut apart.nets {
        net.wires.clear();
        net.flags.clear();
    }
    let mut origin = BTreeMap::new();
    for (index, component) in apart.components.iter_mut().enumerate() {
        let x = index as i32 * APART;
        component.at = Some([x, 0]);
        if let Some((rot, mirror)) = turned.get(&component.reference) {
            component.rot = *rot;
            component.mirror = *mirror;
        }
        origin.insert(format!("component:{}", component.reference), f64::from(x));
    }
    let (_, geometry) = Scene::with_geometry(&apart);
    let mut feet: BTreeMap<String, Foot> = BTreeMap::new();
    for shape in &geometry.shapes {
        let Some(x) = origin.get(&shape.owner) else {
            continue;
        };
        let [l, t, r, b] = shape.bounds;
        let foot = feet.entry(shape.owner[10..].to_owned()).or_insert(Foot {
            all: NOTHING,
            pins: Vec::new(),
        });
        foot.all = join(foot.all, [l - x, t, r - x, b]);
    }
    for pin in &geometry.pins {
        if let (Some(x), Some(foot)) = (origin.get(&pin.owner), feet.get_mut(&pin.owner[10..])) {
            // The stub is part of it too.
            let out = [pin.at[0] - x + pin.facing[0], pin.at[1] + pin.facing[1]];
            foot.all = join(foot.all, [out[0], out[1], out[0], out[1]]);
            foot.pins.push(FootPin {
                pin: pin.pin.clone(),
                net: pin.net.clone(),
                at: [pin.at[0] - x, pin.at[1]],
                facing: pin.facing,
            });
        }
    }
    feet
}

fn direction(word: &str) -> Result<[f64; 2], String> {
    match word {
        "up" => Ok([0.0, -1.0]),
        "down" => Ok([0.0, 1.0]),
        "left" => Ok([-1.0, 0.0]),
        "right" => Ok([1.0, 0.0]),
        _ => Err(format!(
            "\"{word}\" is not a way to face; use up, down, left or right"
        )),
    }
}

/// Puts `reference` beside `of`: `relation` is `right_of`, `left_of`,
/// `above` or `below`. With `facing`, it is first turned so that pin
/// faces that way. Pins the two share are put in line.
pub(crate) fn place_beside(
    circuit: &mut Circuit,
    reference: &str,
    relation: &str,
    of: &str,
    gap: Option<i32>,
    facing: Option<(&str, &str)>,
) -> Result<String, String> {
    if reference == of {
        return Err(format!("{reference} cannot be placed beside itself"));
    }
    let find = |reference: &str| {
        circuit
            .components
            .iter()
            .find(|component| component.reference == reference)
            .ok_or_else(|| format!("there is no component {reference}"))
    };
    let mine = find(reference)?;
    let other = find(of)?;
    let Some(anchor) = other.at else {
        return Err(format!("{of} has no place yet; place it first"));
    };
    if !["right_of", "left_of", "above", "below"].contains(&relation) {
        return Err(format!(
            "\"{relation}\" is not a relation; use right_of, left_of, above or below"
        ));
    }
    let gap = f64::from(gap.unwrap_or(1));

    // Turn it, if a pin is to face a way: as it is if that does, else the
    // first of the eight ways that does.
    let mut pose = (mine.rot, mine.mirror);
    if let Some((pin, way)) = facing {
        let wanted = direction(way)?;
        if !mine.pins.get(pin).is_some_and(Option::is_some) {
            return Err(format!(
                "{reference} has no connected pin \"{pin}\" to face {way}"
            ));
        }
        let mut ways = vec![pose];
        for mirror in [false, true] {
            for rot in [0, 90, 180, 270] {
                ways.push((rot, mirror));
            }
        }
        let faces = |way: &(u16, bool)| {
            let turned = BTreeMap::from([(reference.to_owned(), *way)]);
            feet(circuit, &turned)
                .get(reference)
                .is_some_and(|foot| foot.pins.iter().any(|p| p.pin == pin && p.facing == wanted))
        };
        pose = ways
            .into_iter()
            .find(faces)
            .ok_or_else(|| format!("pin \"{pin}\" of {reference} cannot face {way}"))?;
    }

    let turned = BTreeMap::from([(reference.to_owned(), pose)]);
    let feet = feet(circuit, &turned);
    let (Some(foot), Some(beside)) = (feet.get(reference), feet.get(of)) else {
        return Err(format!("{reference} or {of} cannot be drawn"));
    };
    let anchor = [f64::from(anchor[0]), f64::from(anchor[1])];
    // A pin of each on the same net: those are put in line.
    let shared = foot.pins.iter().find_map(|pin| {
        beside
            .pins
            .iter()
            .find(|other| other.net == pin.net)
            .map(|other| (pin.at, other.at))
    });
    let level = shared.map_or(anchor[1], |(pin, other)| anchor[1] + other[1] - pin[1]);
    let plumb = shared.map_or(anchor[0], |(pin, other)| anchor[0] + other[0] - pin[0]);
    let at = match relation {
        "right_of" => [
            (anchor[0] + beside.all[2] + gap - foot.all[0]).ceil(),
            level,
        ],
        "left_of" => [
            (anchor[0] + beside.all[0] - gap - foot.all[2]).floor(),
            level,
        ],
        "below" => [
            plumb,
            (anchor[1] + beside.all[3] + gap - foot.all[1]).ceil(),
        ],
        _ => [
            plumb,
            (anchor[1] + beside.all[1] - gap - foot.all[3]).floor(),
        ],
    };
    let at = [at[0].round() as i32, at[1].round() as i32];
    let component = circuit
        .components
        .iter_mut()
        .find(|component| component.reference == reference)
        .expect("the component found above");
    component.at = Some(at);
    component.rot = pose.0;
    component.mirror = pose.1;
    Ok(format!(
        "{reference} is {} {of}, at {}, {}",
        relation.replace('_', " "),
        at[0],
        at[1]
    ))
}
