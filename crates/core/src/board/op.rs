//! A change to a board.
//!
//! Like a circuit's, a board's changes are typed operations applied all
//! or none, each saying what it did. An operation refuses only what
//! cannot be carried out; what is merely unfinished stays in the list of
//! what is left. None of them touches the circuit: the parts and nets are
//! its to say.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::left::{devices, nets};
use super::{Board, Footprint, Key, Placed, Point, name_problem, said, shipped_named};
use crate::circuit::{Circuit, is_name};
use crate::parts::Part;

/// What an operation is about: a part by its reference, a port, or a pad
/// for a wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct What {
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad: Option<String>,
}

impl What {
    /// As a command names it: `R1`, `port:in`, `pad:gnd`.
    pub fn parse(text: &str) -> Self {
        let mut what = Self::default();
        if let Some(port) = text.strip_prefix("port:") {
            what.port = Some(port.to_owned());
        } else if let Some(pad) = text.strip_prefix("pad:") {
            what.pad = Some(pad.to_owned());
        } else {
            what.reference = Some(text.to_owned());
        }
        what
    }

    fn key(&self) -> Result<Key<'_>, String> {
        match (&self.reference, &self.port, &self.pad) {
            (Some(reference), None, None) => Ok(Key::Part(reference)),
            (None, Some(port), None) => Ok(Key::Port(port)),
            (None, None, Some(pad)) => Ok(Key::Pad(pad)),
            _ => Err("say what with exactly one of `ref`, `port` and `pad`".to_owned()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardOp {
    /// Gives whatever of the circuit is not on the board yet its usual
    /// footprint: each part, and a pad for each port.
    Fill {},
    /// Says which footprint something has.
    Footprint {
        #[serde(flatten)]
        what: What,
        footprint: String,
    },
    /// The board's edge, as the corners of one closed shape.
    Outline { points: Vec<Point> },
    /// How many copper layers it has.
    Layers { layers: u8 },
    /// A pad for a wire on a net.
    Pad {
        name: String,
        net: String,
        #[serde(default)]
        footprint: Option<String>,
    },
    /// Takes off the board a pad for a wire, or something the circuit no
    /// longer has.
    Forget {
        #[serde(flatten)]
        what: What,
    },
    /// Takes off the board everything the circuit no longer has, and the
    /// copper on nets it no longer has.
    Prune {},
    /// Adds a footprint of the board's own, or replaces it.
    Import { footprint: Footprint },
    /// Takes one of the board's own footprints away, if nothing uses it.
    Unimport { name: String },
}

pub const OP_NAMES: [&str; 9] = [
    "fill",
    "footprint",
    "outline",
    "layers",
    "pad",
    "forget",
    "prune",
    "import",
    "unimport",
];

impl BoardOp {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Fill {} => "fill",
            Self::Footprint { .. } => "footprint",
            Self::Outline { .. } => "outline",
            Self::Layers { .. } => "layers",
            Self::Pad { .. } => "pad",
            Self::Forget { .. } => "forget",
            Self::Prune {} => "prune",
            Self::Import { .. } => "import",
            Self::Unimport { .. } => "unimport",
        }
    }
}

/// Why an operation could not be carried out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpError {
    /// Which of the operations given, counted from one.
    pub index: usize,
    pub op: &'static str,
    pub message: String,
}

impl fmt::Display for OpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}): {}", self.op, self.index, self.message)
    }
}

impl std::error::Error for OpError {}

fn new(key: Key<'_>, net: Option<&str>, footprint: &str) -> Placed {
    let name = |wanted: bool, name: &str| wanted.then(|| name.to_owned());
    let (reference, port, pad) = match key {
        Key::Part(reference) => (name(true, reference), None, None),
        Key::Port(port) => (None, name(true, port), None),
        Key::Pad(pad) => (None, None, name(true, pad)),
    };
    Placed {
        reference,
        port,
        pad,
        net: net.map(str::to_owned),
        footprint: footprint.to_owned(),
        at: None,
        side: "front".to_owned(),
        rot: 0,
        locked: false,
    }
}

impl Board {
    /// The footprint called `name`, whatever its case, or why there is
    /// none: its own spelling is what a board keeps.
    fn footprint_for(&self, name: &str) -> Result<String, String> {
        self.footprints
            .iter()
            .find(|footprint| footprint.name.eq_ignore_ascii_case(name))
            .or_else(|| shipped_named(name))
            .map(|footprint| footprint.name.clone())
            .ok_or_else(|| {
                format!("there is no footprint `{name}`: `daudio board footprints` lists them")
            })
    }

    fn apply(
        &mut self,
        op: &BoardOp,
        circuit: &Circuit,
        catalogue: &[Part],
        changes: &mut Vec<String>,
    ) -> Result<(), String> {
        let in_circuit = |key: Key<'_>| match key {
            Key::Part(reference) => devices(circuit)
                .iter()
                .any(|device| device.reference == reference),
            Key::Port(name) => circuit.ports.iter().any(|port| port.name == name),
            Key::Pad(_) => false,
        };
        match op {
            BoardOp::Fill {} => {
                for device in devices(circuit) {
                    let key = Key::Part(&device.reference);
                    if self.placed(key).is_some() {
                        continue;
                    }
                    let footprint = device.usual(circuit, catalogue).ok_or_else(|| {
                        format!("{} is of a kind that has no footprint", device.said())
                    })?;
                    self.parts.push(new(key, None, footprint));
                    changes.push(format!("{} has the footprint {footprint}", device.said()));
                }
                for port in &circuit.ports {
                    let key = Key::Port(&port.name);
                    if self.placed(key).is_none() {
                        self.parts.push(new(key, None, "WIRE-1"));
                        changes.push(format!(
                            "port {} (net {}) has a pad for its wire, WIRE-1",
                            port.name, port.net
                        ));
                    }
                }
            }
            BoardOp::Footprint { what, footprint } => {
                let key = what.key()?;
                let footprint = self.footprint_for(footprint)?;
                let known = self.placed(key).is_some();
                if !known && !in_circuit(key) {
                    return Err(format!("there is no {key} in the circuit or on the board"));
                }
                match self
                    .parts
                    .iter_mut()
                    .find(|placed| placed.key() == Some(key))
                {
                    Some(placed) if placed.footprint == footprint => {}
                    Some(placed) => {
                        changes.push(format!(
                            "{key} has the footprint {footprint} (it had {})",
                            placed.footprint
                        ));
                        placed.footprint = footprint;
                    }
                    None => {
                        changes.push(format!("{key} has the footprint {footprint}"));
                        self.parts.push(new(key, None, &footprint));
                    }
                }
            }
            BoardOp::Outline { points } => {
                if &self.outline != points {
                    let mut tried = self.clone();
                    tried.outline.clone_from(points);
                    if let Some(problem) = tried
                        .problems()
                        .into_iter()
                        .find(|problem| problem.at == "outline")
                    {
                        return Err(problem.message);
                    }
                    self.outline.clone_from(points);
                    let [left, top, right, bottom] = self.extent().unwrap_or_default();
                    changes.push(if points.is_empty() {
                        "the board has no outline".to_owned()
                    } else {
                        format!(
                            "the board's outline has {} corners and fits in {} by {}",
                            points.len(),
                            said(right - left).trim_end_matches(" mm"),
                            said(bottom - top)
                        )
                    });
                }
            }
            BoardOp::Layers { layers } => {
                if !super::LAYER_COUNTS.contains(layers) {
                    return Err(format!("a board has 2, 4 or 6 copper layers, not {layers}"));
                }
                let names = super::layer_names(*layers);
                if let Some(layer) = self
                    .tracks
                    .iter()
                    .map(|track| &track.layer)
                    .chain(self.zones.iter().map(|zone| &zone.layer))
                    .find(|layer| !names.contains(layer))
                {
                    return Err(format!(
                        "there is copper on {layer}, which a board of {layers} layers has not"
                    ));
                }
                if self.layers != *layers {
                    self.layers = *layers;
                    changes.push(format!("the board has {layers} copper layers"));
                }
            }
            BoardOp::Pad {
                name,
                net,
                footprint,
            } => {
                if !is_name(name) {
                    return Err(format!("`{name}` is not a name for a pad"));
                }
                if !nets(circuit).contains(net.as_str()) {
                    return Err(format!("the circuit has no net `{net}`"));
                }
                let footprint = self.footprint_for(footprint.as_deref().unwrap_or("WIRE-1"))?;
                let key = Key::Pad(name);
                match self
                    .parts
                    .iter_mut()
                    .find(|placed| placed.key() == Some(key))
                {
                    Some(placed)
                        if placed.net.as_deref() == Some(net) && placed.footprint == footprint => {}
                    Some(placed) => {
                        placed.net = Some(net.clone());
                        placed.footprint.clone_from(&footprint);
                        changes.push(format!("pad {name} is on net {net}, as {footprint}"));
                    }
                    None => {
                        self.parts.push(new(key, Some(net), &footprint));
                        changes.push(format!("pad {name} is on net {net}, as {footprint}"));
                    }
                }
            }
            BoardOp::Forget { what } => {
                let key = what.key()?;
                if self.placed(key).is_none() {
                    return Err(format!("{key} is not on the board"));
                }
                if in_circuit(key) {
                    return Err(format!(
                        "{key} is in the circuit, and a board has every part of its circuit; \
                         take it out of the circuit first"
                    ));
                }
                self.parts.retain(|placed| placed.key() != Some(key));
                changes.push(format!("{key} is off the board"));
            }
            BoardOp::Prune {} => {
                let gone: Vec<String> = self
                    .parts
                    .iter()
                    .filter_map(Placed::key)
                    .filter(|key| match key {
                        Key::Pad(_) => false,
                        other => !in_circuit(*other),
                    })
                    .map(|key| key.to_string())
                    .collect();
                self.parts.retain(|placed| {
                    placed
                        .key()
                        .is_none_or(|key| matches!(key, Key::Pad(_)) || in_circuit(key))
                });
                changes.extend(
                    gone.into_iter()
                        .map(|name| format!("{name} is off the board")),
                );
                let nets = nets(circuit);
                let pads = self.parts.len();
                self.parts
                    .retain(|placed| placed.net.as_deref().is_none_or(|net| nets.contains(net)));
                let (tracks, vias, zones) = (self.tracks.len(), self.vias.len(), self.zones.len());
                self.tracks
                    .retain(|track| nets.contains(track.net.as_str()));
                self.vias.retain(|via| nets.contains(via.net.as_str()));
                self.zones.retain(|zone| nets.contains(zone.net.as_str()));
                for (before, after, word) in [
                    (pads, self.parts.len(), "pad"),
                    (tracks, self.tracks.len(), "track"),
                    (vias, self.vias.len(), "via"),
                    (zones, self.zones.len(), "zone"),
                ] {
                    let count = before - after;
                    if count > 0 {
                        changes.push(format!(
                            "{count} {word}{} on nets the circuit no longer has {} gone",
                            if count == 1 { "" } else { "s" },
                            if count == 1 { "is" } else { "are" }
                        ));
                    }
                }
            }
            BoardOp::Import { footprint } => {
                if let Some(problem) = footprint.problems().into_iter().next() {
                    return Err(format!("{}: {problem}", footprint.name));
                }
                if let Some(shipped) = shipped_named(&footprint.name) {
                    return Err(format!(
                        "{} comes with the app; give this one a name of its own",
                        shipped.name
                    ));
                }
                match self
                    .footprints
                    .iter_mut()
                    .find(|known| known.name.eq_ignore_ascii_case(&footprint.name))
                {
                    Some(known) if known == footprint => {}
                    Some(known) => {
                        *known = footprint.clone();
                        changes.push(format!("the footprint {} is replaced", footprint.line()));
                    }
                    None => {
                        self.footprints.push(footprint.clone());
                        changes.push(format!("the board has the footprint {}", footprint.line()));
                    }
                }
            }
            BoardOp::Unimport { name } => {
                if let Some(problem) = name_problem(name) {
                    return Err(problem);
                }
                let Some(known) = self
                    .footprints
                    .iter()
                    .position(|footprint| footprint.name.eq_ignore_ascii_case(name))
                else {
                    return Err(format!(
                        "the board has no footprint of its own called `{name}`"
                    ));
                };
                let name = self.footprints[known].name.clone();
                let users: Vec<String> = self
                    .parts
                    .iter()
                    .filter(|placed| placed.footprint == name)
                    .filter_map(|placed| placed.key().map(|key| key.to_string()))
                    .collect();
                if !users.is_empty() {
                    return Err(format!("{name} is the footprint of {}", users.join(", ")));
                }
                self.footprints.remove(known);
                changes.push(format!("the footprint {name} is gone"));
            }
        }
        Ok(())
    }

    /// The board after `ops`, and what each changed: all of them, or
    /// none and why not.
    pub fn changed_by(
        &self,
        ops: &[BoardOp],
        circuit: &Circuit,
        catalogue: &[Part],
    ) -> Result<(Self, Vec<String>), OpError> {
        let mut board = self.clone();
        let mut changes = Vec::new();
        for (index, op) in ops.iter().enumerate() {
            board
                .apply(op, circuit, catalogue, &mut changes)
                .map_err(|message| OpError {
                    index: index + 1,
                    op: op.name(),
                    message,
                })?;
        }
        board.order();
        Ok((board, changes))
    }

    /// A new board for a circuit: every part with its usual footprint, a
    /// pad for each port's wire and one for each ground.
    pub fn started(circuit: &Circuit, catalogue: &[Part]) -> Result<(Self, Vec<String>), OpError> {
        let mut ops = vec![BoardOp::Fill {}];
        ops.extend(
            circuit
                .nets
                .iter()
                .filter(|net| net.class == "ground")
                .map(|net| BoardOp::Pad {
                    name: net.name.clone(),
                    net: net.name.clone(),
                    footprint: None,
                }),
        );
        Self::empty().changed_by(&ops, circuit, catalogue)
    }
}
