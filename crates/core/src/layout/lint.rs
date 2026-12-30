//! What makes a drawing hard to read, each as a finding that says where
//! and what to do. A circuit can be right and drawn badly: these are not
//! `Circuit::problems`, which are about the circuit itself.

use std::collections::BTreeMap;
use std::fmt;

use serde::Serialize;

use super::{Box4, grown, named, overlap};
use crate::circuit::{Arrangement, Circuit};
use crate::scene::{Geometry, Scene, Shape, ShapeKind};

/// One thing wrong with the drawing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// A short name for the kind of finding: `overlap`, `crossings`.
    pub rule: &'static str,
    /// What it is about: `R1`, `nets.vcc`, `stages.gain`.
    pub at: String,
    pub message: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.at, self.message)
    }
}

/// How many crossings of wires a circuit of this many components may
/// have before it is a finding: two, and one more for every ten. On
/// the single sheet, where the nets between the stages are wires too,
/// twice as many.
pub fn crossings_allowed(components: usize, arrangement: Arrangement) -> usize {
    let staged = 2 + components / 10;
    match arrangement {
        Arrangement::Staged => staged,
        Arrangement::Single => 2 * staged,
    }
}

fn wire_box(wire: Box4) -> Box4 {
    [
        wire[0].min(wire[2]),
        wire[1].min(wire[3]),
        wire[0].max(wire[2]),
        wire[1].max(wire[3]),
    ]
}

/// Whether a wire passes through a box, not merely along its edge.
fn passes(wire: Box4, through: Box4) -> bool {
    let [l, t, r, b] = wire_box(wire);
    l < through[2]
        && through[0] < r + 1e-9
        && t < through[3]
        && through[1] < b + 1e-9
        && r > through[0]
        && b > through[1]
        || (l == r && l > through[0] && l < through[2] && t < through[3] && b > through[1])
        || (t == b && t > through[1] && t < through[3] && l < through[2] && r > through[0])
}

/// Where a key is in the file, as findings and problems write it.
fn place_of(key: &str) -> String {
    match key.split_once(':') {
        Some(("component", name)) => name.to_owned(),
        Some((kind, name)) => format!("{kind}s.{name}"),
        None => key.to_owned(),
    }
}

/// What makes this circuit's drawing hard to read. Empty when it reads
/// well.
pub fn lint(circuit: &Circuit) -> Vec<Finding> {
    let (_, geometry) = Scene::with_geometry(circuit);
    let mut findings = Vec::new();
    let mut find = |rule: &'static str, at: String, message: String| {
        findings.push(Finding { rule, at, message });
    };

    // Not placed: drawn in the plain grid, which is not a schematic.
    let unplaced: Vec<&str> = circuit
        .components
        .iter()
        .filter(|component| component.at.is_none())
        .map(|component| component.reference.as_str())
        .collect();
    if !unplaced.is_empty() {
        let shown: Vec<&str> = unplaced.iter().take(8).copied().collect();
        let more = match unplaced.len() - shown.len() {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        find(
            "unplaced",
            shown[0].to_owned(),
            format!(
                "{}{more} {} no place; place {}, or tidy the stage",
                shown.join(", "),
                if unplaced.len() == 1 { "has" } else { "have" },
                if unplaced.len() == 1 { "it" } else { "them" },
            ),
        );
    }
    for port in circuit.ports.iter().filter(|port| port.at.is_none()) {
        find(
            "unplaced",
            format!("ports.{}", port.name),
            "it has no place; move it to where its net begins or ends".to_owned(),
        );
    }

    let Geometry { shapes, pins } = &geometry;
    let of = |kind: ShapeKind| shapes.iter().filter(move |shape| shape.kind == kind);
    let symbols: Vec<&Shape> = of(ShapeKind::Symbol).collect();
    let labels: Vec<&Shape> = of(ShapeKind::Label).collect();
    let wires: Vec<&Shape> = of(ShapeKind::Wire).collect();
    let frames: Vec<&Shape> = of(ShapeKind::Frame).collect();
    // What a mark is, for a sentence.
    let thing = |shape: &Shape| {
        if shape.mark {
            format!("the {} mark at {}", shape.note, named(&shape.owner))
        } else {
            named(&shape.owner)
        }
    };

    // Symbols on top of each other.
    for (index, a) in symbols.iter().enumerate() {
        for b in &symbols[index + 1..] {
            // A ground or rail at a component's own pin touches it.
            if a.owner == b.owner && (a.mark != b.mark || !a.mark) {
                continue;
            }
            if overlap(grown(a.bounds, -0.05), grown(b.bounds, -0.05)) {
                find(
                    "overlap",
                    place_of(&a.owner),
                    format!("{} is drawn over {}; move one of them", thing(a), thing(b)),
                );
            }
        }
    }

    // Text over text, and text over somebody else's symbol.
    for (index, a) in labels.iter().enumerate() {
        for b in &labels[index + 1..] {
            // A stage's name may run over its own frame's corner only.
            if overlap(grown(a.bounds, -0.05), grown(b.bounds, -0.05)) {
                find(
                    "label",
                    place_of(&a.owner),
                    format!(
                        "the text \"{}\" of {} is over the text \"{}\" of {}; move one apart",
                        a.note,
                        named(&a.owner),
                        b.note,
                        named(&b.owner)
                    ),
                );
            }
        }
        for symbol in &symbols {
            if symbol.owner == a.owner {
                continue;
            }
            if overlap(grown(a.bounds, -0.05), grown(symbol.bounds, -0.05)) {
                find(
                    "label",
                    place_of(&a.owner),
                    format!(
                        "the text \"{}\" of {} is over {}; move one apart",
                        a.note,
                        named(&a.owner),
                        thing(symbol)
                    ),
                );
            }
        }
    }

    // Wires: straight, through nothing, and ending on something.
    let mut crossings = 0;
    for (index, wire) in wires.iter().enumerate() {
        let [x1, y1, x2, y2] = wire.bounds;
        let at = format!("nets.{}", wire.note);
        let from_to = format!("from {x1}, {y1} to {x2}, {y2}");
        if x1 != x2 && y1 != y2 {
            find(
                "diagonal",
                at.clone(),
                format!(
                    "the wire {from_to} is diagonal; draw it as a horizontal and a vertical piece"
                ),
            );
            continue;
        }
        for symbol in &symbols {
            if passes(wire.bounds, grown(symbol.bounds, -0.4)) {
                find(
                    "through",
                    at.clone(),
                    format!(
                        "the wire {from_to} goes through {}; take it around",
                        thing(symbol)
                    ),
                );
            }
        }
        for label in &labels {
            if passes(wire.bounds, grown(label.bounds, -0.1)) {
                find(
                    "through",
                    at.clone(),
                    format!(
                        "the wire {from_to} goes through the text \"{}\" of {}; take it around",
                        label.note,
                        named(&label.owner)
                    ),
                );
            }
        }
        for other in &wires[index + 1..] {
            if other.note == wire.note {
                continue;
            }
            let (a, b) = (wire_box(wire.bounds), wire_box(other.bounds));
            let level = |w: Box4| w[1] == w[3];
            if level(a) == level(b) {
                // Side by side on the same line.
                let along = if level(a) {
                    a[1] == b[1] && a[0] < b[2] && b[0] < a[2]
                } else {
                    a[0] == b[0] && a[1] < b[3] && b[1] < a[3]
                };
                if along {
                    find(
                        "along",
                        at.clone(),
                        format!(
                            "the wire {from_to} runs along a wire of the net {}; they look joined. \
                             Move one aside",
                            other.note
                        ),
                    );
                }
            } else {
                let (h, v) = if level(a) { (a, b) } else { (b, a) };
                let touches = v[0] >= h[0] && v[0] <= h[2] && h[1] >= v[1] && h[1] <= v[3];
                let inside = v[0] > h[0] && v[0] < h[2] && h[1] > v[1] && h[1] < v[3];
                if inside {
                    crossings += 1;
                } else if touches {
                    find(
                        "along",
                        at.clone(),
                        format!(
                            "the wire {from_to} touches a wire of the net {}; they look joined. \
                             Move one aside",
                            other.note
                        ),
                    );
                }
            }
        }
    }
    let allowed = crossings_allowed(circuit.components.len(), circuit.shows());
    if crossings > allowed {
        find(
            "crossings",
            "nets".to_owned(),
            format!(
                "wires cross in {crossings} places; more than {allowed} is hard to follow here. \
                 Give a net that crosses many others its name at each pin instead of wires"
            ),
        );
    }

    // A wire's end that reaches nothing of its net.
    let mut by_net: BTreeMap<&str, Vec<Box4>> = BTreeMap::new();
    for wire in &wires {
        by_net.entry(&wire.note).or_default().push(wire.bounds);
    }
    for (net, own) in &by_net {
        let line = circuit.nets.iter().find(|line| line.name == *net);
        for (index, wire) in own.iter().enumerate() {
            for end in [[wire[0], wire[1]], [wire[2], wire[3]]] {
                let on_pin = pins.iter().any(|pin| pin.net == *net && pin.at == end);
                let on_flag = line.is_some_and(|line| {
                    line.flags
                        .iter()
                        .any(|flag| [f64::from(flag.at[0]), f64::from(flag.at[1])] == end)
                });
                let on_wire = own.iter().enumerate().any(|(other, wire)| {
                    let [l, t, r, b] = wire_box(*wire);
                    other != index && end[0] >= l && end[0] <= r && end[1] >= t && end[1] <= b
                });
                if !(on_pin || on_flag || on_wire) {
                    find(
                        "loose",
                        format!("nets.{net}"),
                        format!(
                            "a wire ends at {}, {} on nothing; take it to a pin of the net or \
                             remove it",
                            end[0], end[1]
                        ),
                    );
                }
            }
        }
    }

    // Ground points down and a rail points up, but the rail of a supply
    // under the ground, which points down.
    let below = circuit.supplies_under();
    for net in &circuit.nets {
        let under = net.class == "supply" && below.contains(&net.name);
        for flag in &net.flags {
            let wrong = match (net.class.as_str(), flag.rot, under) {
                ("ground", 180, _) => Some("the ground symbol points up"),
                ("ground", 90 | 270, _) => Some("the ground symbol points sideways"),
                ("supply", 180, false) => Some("the rail points down"),
                ("supply", 0, true) => Some("the rail of a supply under the ground points up"),
                ("supply", 90 | 270, _) => Some("the rail points sideways"),
                _ => None,
            };
            if let Some(wrong) = wrong {
                find(
                    "upside-down",
                    format!("nets.{}", net.name),
                    format!(
                        "at {}, {} {wrong}; turn it to {}",
                        flag.at[0],
                        flag.at[1],
                        if under { 180 } else { 0 }
                    ),
                );
            }
        }
    }

    // A stage much wider than the ones beside it.
    for (index, frame) in frames.iter().enumerate() {
        let width = |frame: &Shape| frame.bounds[2] - frame.bounds[0];
        let height = frame.bounds[3] - frame.bounds[1];
        let beside: Vec<f64> = [index.checked_sub(1), Some(index + 1)]
            .into_iter()
            .flatten()
            .filter_map(|other| frames.get(other))
            .map(|other| width(other))
            .collect();
        let widest = beside.iter().copied().fold(0.0, f64::max);
        if !beside.is_empty() && width(frame) > 3.0 * height && width(frame) > 2.0 * widest {
            find(
                "wide",
                place_of(&frame.owner),
                format!(
                    "the stage is {:.0} wide and {:.0} tall, more than twice as wide as the \
                     stages beside it; stack some of it, or tidy the stage",
                    width(frame),
                    height
                ),
            );
        }
    }
    findings
}
