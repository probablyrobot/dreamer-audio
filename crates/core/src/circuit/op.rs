//! Changes to a circuit. Every change anyone makes is one of these: the
//! agent, the command line and the pages send the same thing, and nobody
//! edits the file by hand.
//!
//! An operation that cannot be carried out (no such component, a pin the
//! kind does not have, a name already taken) is refused with a sentence
//! and changes nothing. What is merely unfinished, such as a pin not yet
//! connected, is not refused: `Circuit::problems` says it afterwards.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::validate::{is_name, is_rotation};
use super::{
    Arrangement, Circuit, Component, Control, ControlKind, Drawn, Flag, NET_CLASSES, Net,
    PORT_KINDS, Point, Port, Probe, Setting, Stage, Termination, closest_kind, kind_named,
    split_reference,
};

/// Which text of a component `set` changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Value,
    Model,
    Part,
    Stage,
}

/// One change. In JSON: `{"op": "connect", "ref": "R1", "pin": "1", "net": "vcc"}`.
// A port with its source and its load is several times the size of
// the others. Operations come a few at a time and are applied at once:
// none is kept in number, so a box in a pattern is not worth the room.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum CircuitOp {
    /// The circuit's own name and description.
    Describe {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        description: Option<String>,
    },
    /// Where the circuit came from, for one that is somebody else's:
    /// read from a `file`, or `transcribed` from a drawing. Said again,
    /// it is unverified again.
    Origin {
        source: String,
        how: String,
    },
    /// What was held against the source and agreed: a transcription is
    /// unverified until this is said.
    Checked {
        what: String,
    },
    /// A new component. Pins not named start unconnected.
    Add {
        #[serde(rename = "ref")]
        reference: String,
        kind: String,
        #[serde(default)]
        value: Option<String>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        part: Option<String>,
        #[serde(default)]
        pins: BTreeMap<String, Option<String>>,
        #[serde(default)]
        stage: Option<String>,
        #[serde(default)]
        at: Option<Point>,
        #[serde(default)]
        rot: u16,
        #[serde(default)]
        mirror: bool,
    },
    /// Takes a component out, with its control and any probe through it.
    Remove {
        #[serde(rename = "ref")]
        reference: String,
    },
    /// Makes a component another kind, keeping its name, its place and the
    /// nets of pins that have the same name. `pins` says where the others
    /// go: old pin to new pin.
    Replace {
        #[serde(rename = "ref")]
        reference: String,
        kind: String,
        #[serde(default)]
        value: Option<String>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        part: Option<String>,
        #[serde(default)]
        pins: BTreeMap<String, String>,
    },
    /// Sets a component's value, model, part or stage; no value clears it.
    Set {
        #[serde(rename = "ref")]
        reference: String,
        field: Field,
        #[serde(default)]
        value: Option<String>,
    },
    Connect {
        #[serde(rename = "ref")]
        reference: String,
        pin: String,
        net: String,
    },
    Disconnect {
        #[serde(rename = "ref")]
        reference: String,
        pin: String,
    },
    /// Renames a net everywhere. Onto a net that exists only with `merge`,
    /// which joins the two.
    RenameNet {
        from: String,
        to: String,
        #[serde(default)]
        merge: bool,
    },
    NetClass {
        net: String,
        class: String,
    },
    /// Sets a control, making it if the device has none yet.
    Control {
        #[serde(rename = "ref")]
        reference: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        setting: Option<Setting>,
    },
    RemoveControl {
        #[serde(rename = "ref")]
        reference: String,
    },
    AddProbe {
        name: String,
        #[serde(default)]
        net: Option<String>,
        #[serde(default)]
        minus: Option<String>,
        #[serde(default)]
        through: Option<String>,
        #[serde(default)]
        at: Option<Point>,
    },
    RemoveProbe {
        name: String,
    },
    AddPort {
        name: String,
        kind: String,
        net: String,
        #[serde(default)]
        source: Option<Termination>,
        #[serde(default)]
        load: Option<Termination>,
        #[serde(default)]
        voltage: Option<String>,
        #[serde(default)]
        resistance: Option<String>,
        #[serde(default)]
        level: Option<String>,
        #[serde(default)]
        at: Option<Point>,
        #[serde(default)]
        rot: u16,
    },
    RemovePort {
        name: String,
    },
    /// A new stage, last, or before another.
    AddStage {
        id: String,
        name: String,
        #[serde(default)]
        before: Option<String>,
    },
    RenameStage {
        id: String,
        name: String,
    },
    /// Puts the stages in this order; every stage is named once.
    OrderStages {
        ids: Vec<String>,
    },
    /// Removes a stage; its components stay, in no stage.
    RemoveStage {
        id: String,
    },
    /// Places a component (`R1`), a port (`port:in`) or a probe
    /// (`probe:out`); with no point, takes its place away.
    Move {
        item: String,
        #[serde(default)]
        at: Option<Point>,
        /// The arrangement this changes: `staged`, which none given
        /// is, or `single`.
        #[serde(default)]
        sheet: Option<String>,
    },
    /// Turns a component or a port: 0, 90, 180 or 270.
    Rotate {
        item: String,
        rot: u16,
        /// The arrangement this changes: `staged`, which none given
        /// is, or `single`.
        #[serde(default)]
        sheet: Option<String>,
    },
    Mirror {
        #[serde(rename = "ref")]
        reference: String,
        mirror: bool,
        /// The arrangement this changes: `staged`, which none given
        /// is, or `single`.
        #[serde(default)]
        sheet: Option<String>,
    },
    /// Draws wires of a net: `[x1, y1, x2, y2]` each.
    Wire {
        net: String,
        wires: Vec<[i32; 4]>,
        /// The arrangement this changes: `staged`, which none given
        /// is, or `single`.
        #[serde(default)]
        sheet: Option<String>,
    },
    Unwire {
        net: String,
        wires: Vec<[i32; 4]>,
        /// The arrangement this changes: `staged`, which none given
        /// is, or `single`.
        #[serde(default)]
        sheet: Option<String>,
    },
    /// Draws the net's symbol (ground, rail or name) at a point.
    Flag {
        net: String,
        at: Point,
        #[serde(default)]
        rot: u16,
        /// The arrangement this changes: `staged`, which none given
        /// is, or `single`.
        #[serde(default)]
        sheet: Option<String>,
    },
    Unflag {
        net: String,
        at: Point,
        /// The arrangement this changes: `staged`, which none given
        /// is, or `single`.
        #[serde(default)]
        sheet: Option<String>,
    },
    /// Places a component beside another without working out where:
    /// `relation` is `right_of`, `left_of`, `above` or `below`. With
    /// `pin` and `faces` (`up`, `down`, `left`, `right`) it is first
    /// turned so that pin faces that way. Pins the two share are put in
    /// line.
    Place {
        #[serde(rename = "ref")]
        reference: String,
        relation: String,
        of: String,
        #[serde(default)]
        gap: Option<i32>,
        #[serde(default)]
        pin: Option<String>,
        #[serde(default)]
        faces: Option<String>,
        /// The arrangement this changes: `staged`, which none given
        /// is, or `single`.
        #[serde(default)]
        sheet: Option<String>,
    },
    /// Lays out the whole circuit, or one stage where it is: places,
    /// turns and wires, replacing those there were.
    Tidy {
        #[serde(default)]
        stage: Option<String>,
        /// The arrangement this changes: `staged`, which none given
        /// is, or `single`.
        #[serde(default)]
        sheet: Option<String>,
    },
    /// Draws as wires the signal nets that have none, where that can be
    /// done well. Moves nothing.
    Route {
        /// The arrangement this changes: `staged`, which none given
        /// is, or `single`.
        #[serde(default)]
        sheet: Option<String>,
    },
}

/// Why a change was refused. Nothing was changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpError {
    /// Which operation of the batch, from 0.
    pub index: usize,
    /// How many there were.
    pub of: usize,
    /// Its name, as written in `"op"`.
    pub op: &'static str,
    pub message: String,
}

impl fmt::Display for OpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.of > 1 {
            write!(
                f,
                "change {} of {} ({}): ",
                self.index + 1,
                self.of,
                self.op
            )?;
        }
        write!(f, "{}; nothing was changed", self.message)
    }
}

impl std::error::Error for OpError {}

type Done = Result<String, String>;

/// Where something is placed, and how it is turned if it can be.
type Placed<'a> = (&'a mut Option<Point>, Option<&'a mut u16>);

fn rotation(rot: u16) -> Result<(), String> {
    if is_rotation(rot) {
        Ok(())
    } else {
        Err(format!("{rot} is not a rotation; use 0, 90, 180 or 270"))
    }
}

fn name_for(what: &str, name: &str) -> Result<(), String> {
    if is_name(name) {
        Ok(())
    } else {
        Err(format!(
            "\"{name}\" is not a name for {what}; use letters, digits and _ - + ."
        ))
    }
}

fn point(at: Point) -> String {
    format!("{}, {}", at[0], at[1])
}

/// Every operation, as written in `"op"`.
pub const OP_NAMES: [&str; 31] = [
    "describe",
    "origin",
    "checked",
    "add",
    "remove",
    "replace",
    "set",
    "connect",
    "disconnect",
    "rename_net",
    "net_class",
    "control",
    "remove_control",
    "add_probe",
    "remove_probe",
    "add_port",
    "remove_port",
    "add_stage",
    "rename_stage",
    "order_stages",
    "remove_stage",
    "move",
    "rotate",
    "mirror",
    "wire",
    "unwire",
    "flag",
    "unflag",
    "place",
    "tidy",
    "route",
];

impl CircuitOp {
    /// The arrangement a change to the drawing says it is to; none for
    /// one that says nothing, or is not to the drawing.
    pub fn sheet(&self) -> Option<&str> {
        match self {
            Self::Move { sheet, .. }
            | Self::Rotate { sheet, .. }
            | Self::Mirror { sheet, .. }
            | Self::Wire { sheet, .. }
            | Self::Unwire { sheet, .. }
            | Self::Flag { sheet, .. }
            | Self::Unflag { sheet, .. }
            | Self::Place { sheet, .. }
            | Self::Tidy { sheet, .. }
            | Self::Route { sheet } => sheet.as_deref(),
            _ => None,
        }
    }

    /// The same change, to this arrangement. Only a change to the
    /// drawing has one.
    pub fn on_sheet(mut self, to: Option<String>) -> Result<Self, String> {
        let name = self.name();
        match &mut self {
            Self::Move { sheet, .. }
            | Self::Rotate { sheet, .. }
            | Self::Mirror { sheet, .. }
            | Self::Wire { sheet, .. }
            | Self::Unwire { sheet, .. }
            | Self::Flag { sheet, .. }
            | Self::Unflag { sheet, .. }
            | Self::Place { sheet, .. }
            | Self::Tidy { sheet, .. }
            | Self::Route { sheet } => *sheet = to,
            _ if to.is_none() => {}
            _ => {
                return Err(format!(
                    "`{name}` is not a change to the drawing: an arrangement goes with move, \
                     rotate, mirror, wire, unwire, flag, unflag, place, tidy and route"
                ));
            }
        }
        Ok(self)
    }

    /// As written in `"op"`.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Describe { .. } => "describe",
            Self::Origin { .. } => "origin",
            Self::Checked { .. } => "checked",
            Self::Add { .. } => "add",
            Self::Remove { .. } => "remove",
            Self::Replace { .. } => "replace",
            Self::Set { .. } => "set",
            Self::Connect { .. } => "connect",
            Self::Disconnect { .. } => "disconnect",
            Self::RenameNet { .. } => "rename_net",
            Self::NetClass { .. } => "net_class",
            Self::Control { .. } => "control",
            Self::RemoveControl { .. } => "remove_control",
            Self::AddProbe { .. } => "add_probe",
            Self::RemoveProbe { .. } => "remove_probe",
            Self::AddPort { .. } => "add_port",
            Self::RemovePort { .. } => "remove_port",
            Self::AddStage { .. } => "add_stage",
            Self::RenameStage { .. } => "rename_stage",
            Self::OrderStages { .. } => "order_stages",
            Self::RemoveStage { .. } => "remove_stage",
            Self::Move { .. } => "move",
            Self::Rotate { .. } => "rotate",
            Self::Mirror { .. } => "mirror",
            Self::Wire { .. } => "wire",
            Self::Unwire { .. } => "unwire",
            Self::Flag { .. } => "flag",
            Self::Unflag { .. } => "unflag",
            Self::Place { .. } => "place",
            Self::Tidy { .. } => "tidy",
            Self::Route { .. } => "route",
        }
    }
}

impl Circuit {
    /// The circuit after these changes, and a sentence for each. All of
    /// them or none: the first that cannot be made refuses the lot.
    pub fn changed_by(&self, ops: &[CircuitOp]) -> Result<(Self, Vec<String>), OpError> {
        let mut circuit = self.clone();
        let mut done = Vec::with_capacity(ops.len());
        for (index, op) in ops.iter().enumerate() {
            match circuit.change(op) {
                Ok(sentence) => done.push(sentence),
                Err(message) => {
                    return Err(OpError {
                        index,
                        of: ops.len(),
                        op: op.name(),
                        message,
                    });
                }
            }
            circuit.sweep_nets();
            circuit.sweep_single();
        }
        Ok((circuit, done))
    }

    fn component(&mut self, reference: &str) -> Result<&mut Component, String> {
        self.components
            .iter_mut()
            .find(|component| component.reference == reference)
            .ok_or_else(|| format!("there is no component {reference}"))
    }

    fn has_stage(&self, id: &str) -> Result<(), String> {
        if self.stages.iter().any(|stage| stage.id == id) {
            Ok(())
        } else {
            Err(format!("there is no stage \"{id}\""))
        }
    }

    fn net_exists(&self, name: &str) -> bool {
        self.nets.iter().any(|net| net.name == name)
            || self.used_nets().iter().any(|used| used == name)
    }

    /// The net's line in the file, made if it has none.
    fn net(&mut self, name: &str) -> &mut Net {
        let at = match self.nets.iter().position(|net| net.name == name) {
            Some(at) => at,
            None => {
                self.nets.push(Net {
                    name: name.to_owned(),
                    class: "signal".to_owned(),
                    wires: Vec::new(),
                    flags: Vec::new(),
                });
                self.nets.len() - 1
            }
        };
        &mut self.nets[at]
    }

    /// Gives every net in use a line, and drops the lines of nets that
    /// nothing is on and nothing is drawn for. The ground stays.
    fn sweep_nets(&mut self) {
        let used = self.used_nets();
        for name in &used {
            self.net(name);
        }
        self.nets.retain(|net| {
            used.contains(&net.name)
                || !net.wires.is_empty()
                || !net.flags.is_empty()
                || net.class == "ground"
        });
    }

    /// The device a control belongs to, and what kind of setting it has.
    fn control_kind(&self, device: &str) -> Result<ControlKind, String> {
        self.components
            .iter()
            .filter(|component| {
                split_reference(&component.reference).is_some_and(|(of, _)| of == device)
            })
            .find_map(|component| kind_named(&component.kind)?.control)
            .ok_or_else(|| format!("there is no potentiometer, trimmer or switch called {device}"))
    }

    /// One change. One to the single sheet is made on a copy whose own
    /// places are that sheet's, by the same code as one to the staged
    /// drawing, and the copy's places are kept.
    fn change(&mut self, op: &CircuitOp) -> Done {
        let said = match Arrangement::named(op.sheet())? {
            Arrangement::Staged => self.change_here(op)?,
            Arrangement::Single => {
                let mut copy = self.arranged(Arrangement::Single);
                let said = match op {
                    CircuitOp::Tidy { stage: Some(_), .. } => {
                        return Err(
                            "the single sheet is laid out whole: leave the stage out".to_owned()
                        );
                    }
                    CircuitOp::Tidy { .. } => crate::layout::tidy_single(&mut copy)?,
                    _ => copy.change_here(op)?,
                };
                self.keep_single(&copy);
                format!("{said}, on the single sheet")
            }
        };
        if let CircuitOp::RenameNet { from, to, .. } = op
            && let Some(places) = &mut self.single
        {
            // What was drawn of the net goes with it; joined to another,
            // it is drawn with that one's.
            let mut moved: Vec<Drawn> = Vec::new();
            places.nets.retain(|drawn| {
                let gone = drawn.name == *from;
                if gone {
                    moved.push(drawn.clone());
                }
                !gone
            });
            for old in moved {
                match places.nets.iter_mut().find(|drawn| drawn.name == *to) {
                    Some(into) => {
                        into.wires.extend(old.wires);
                        into.flags.extend(old.flags);
                    }
                    None => places.nets.push(Drawn {
                        name: to.clone(),
                        ..old
                    }),
                }
            }
        }
        Ok(said)
    }

    fn change_here(&mut self, op: &CircuitOp) -> Done {
        match op {
            CircuitOp::Describe { name, description } => {
                if name.is_none() && description.is_none() {
                    return Err("give a name, a description or both".to_owned());
                }
                if let Some(name) = name {
                    self.name.clone_from(name);
                }
                if let Some(description) = description {
                    self.description.clone_from(description);
                }
                Ok("described the circuit".to_owned())
            }
            CircuitOp::Origin { source, how } => {
                let source = source.trim();
                if source.is_empty() {
                    return Err(
                        "say where the circuit came from: an address, or a title and its author"
                            .to_owned(),
                    );
                }
                if !super::ORIGINS.contains(&how.as_str()) {
                    return Err(format!(
                        "`{how}` is not a way a circuit comes here; it is {}",
                        super::ORIGINS.join(" or ")
                    ));
                }
                let origin = super::Origin {
                    source: source.to_owned(),
                    how: how.clone(),
                    checked: String::new(),
                };
                let said = origin.said();
                self.origin = Some(origin);
                Ok(said)
            }
            CircuitOp::Checked { what } => {
                let what = what.trim();
                if what.is_empty() {
                    return Err(
                        "say what was held against the source and agreed: the voltages at rest, \
                         the gain"
                            .to_owned(),
                    );
                }
                let Some(origin) = &mut self.origin else {
                    return Err(
                        "the circuit has no origin to be checked against; say where it came \
                         from first, with `origin`"
                            .to_owned(),
                    );
                };
                what.clone_into(&mut origin.checked);
                Ok(origin.said())
            }
            CircuitOp::Add {
                reference,
                kind,
                value,
                model,
                part,
                pins,
                stage,
                at,
                rot,
                mirror,
            } => {
                if split_reference(reference).is_none() {
                    return Err(format!(
                        "\"{reference}\" is not a reference; write capital letters, a number \
                         and for a section a small letter: R1, RV2, V1a"
                    ));
                }
                if self.components.iter().any(|c| c.reference == *reference) {
                    return Err(format!("there is already a component {reference}"));
                }
                let known = known_kind(kind)?;
                rotation(*rot)?;
                if let Some(stage) = stage {
                    self.has_stage(stage)?;
                }
                let mut all: BTreeMap<String, Option<String>> = known
                    .pins
                    .iter()
                    .map(|pin| ((*pin).to_owned(), None))
                    .collect();
                for (pin, net) in pins {
                    has_pin(known, pin)?;
                    if let Some(net) = net {
                        name_for("a net", net)?;
                    }
                    all.insert(pin.clone(), net.clone());
                }
                self.components.push(Component {
                    reference: reference.clone(),
                    kind: kind.clone(),
                    value: value.clone(),
                    model: model.clone(),
                    part: part.clone(),
                    pins: all,
                    stage: stage.clone(),
                    at: *at,
                    rot: *rot,
                    mirror: *mirror,
                });
                let what = [Some(kind.replace('_', " ")), value.clone(), model.clone()];
                let what: Vec<String> = what.into_iter().flatten().collect();
                Ok(format!("added {reference} ({})", what.join(" ")))
            }
            CircuitOp::Remove { reference } => {
                self.component(reference)?;
                self.components.retain(|c| c.reference != *reference);
                let mut also = Vec::new();
                let device = split_reference(reference).map_or(reference.as_str(), |(d, _)| d);
                if self.control_kind(device).is_err() {
                    let before = self.controls.len();
                    self.controls.retain(|control| control.reference != device);
                    if self.controls.len() < before {
                        also.push("its control".to_owned());
                    }
                }
                for probe in &self.probes {
                    if probe.through.as_deref() == Some(reference) {
                        also.push(format!("the probe {}", probe.name));
                    }
                }
                self.probes
                    .retain(|probe| probe.through.as_deref() != Some(reference));
                Ok(if also.is_empty() {
                    format!("removed {reference}")
                } else {
                    format!("removed {reference}, and {}", also.join(" and "))
                })
            }
            CircuitOp::Replace {
                reference,
                kind,
                value,
                model,
                part,
                pins,
            } => {
                let known = known_kind(kind)?;
                let old = self.component(reference)?.clone();
                for (from, to) in pins {
                    if !old.pins.contains_key(from) {
                        return Err(format!("{reference} has no pin \"{from}\""));
                    }
                    has_pin(known, to)?;
                }
                let mut new: BTreeMap<String, Option<String>> = known
                    .pins
                    .iter()
                    .map(|pin| ((*pin).to_owned(), None))
                    .collect();
                let mut left = Vec::new();
                for (pin, net) in &old.pins {
                    let to = pins.get(pin).unwrap_or(pin);
                    if known.has_pin(to)
                        && (pins.contains_key(pin) || !pins.values().any(|t| t == pin))
                    {
                        new.insert(to.clone(), net.clone());
                    } else if net.is_some() {
                        left.push(pin.clone());
                    }
                }
                let component = self.component(reference)?;
                component.kind.clone_from(kind);
                component.value.clone_from(value);
                component.model.clone_from(model);
                component.part.clone_from(part);
                component.pins = new;
                // A control that no longer fits the device goes.
                let device = split_reference(reference).map_or(reference.as_str(), |(d, _)| d);
                let fits = |control: &Control, wanted: ControlKind| match (wanted, &control.setting)
                {
                    (ControlKind::Rotation, Setting::Rotation(_)) => true,
                    (ControlKind::Positions(known), Setting::Position(position)) => {
                        known.contains(&position.as_str())
                    }
                    _ => false,
                };
                let wanted = self.control_kind(device).ok();
                self.controls.retain(|control| {
                    control.reference != device
                        || wanted.is_some_and(|wanted| fits(control, wanted))
                });
                let mut sentence = format!("{reference} is now {}", known.phrase);
                if !left.is_empty() {
                    sentence.push_str(&format!(
                        "; what was on pin {} is no longer connected to it",
                        left.join(" and ")
                    ));
                }
                Ok(sentence)
            }
            CircuitOp::Set {
                reference,
                field,
                value,
            } => {
                if let (Field::Stage, Some(stage)) = (field, value) {
                    self.has_stage(stage)?;
                }
                let component = self.component(reference)?;
                let (slot, word) = match field {
                    Field::Value => (&mut component.value, "value"),
                    Field::Model => (&mut component.model, "model"),
                    Field::Part => (&mut component.part, "part"),
                    Field::Stage => (&mut component.stage, "stage"),
                };
                slot.clone_from(value);
                Ok(match value {
                    Some(value) => format!("{reference}: {word} is {value}"),
                    None => format!("{reference}: no {word}"),
                })
            }
            CircuitOp::Connect {
                reference,
                pin,
                net,
            } => {
                name_for("a net", net)?;
                let component = self.component(reference)?;
                if let Some(known) = kind_named(&component.kind) {
                    has_pin(known, pin)?;
                }
                let was = component
                    .pins
                    .insert(pin.clone(), Some(net.clone()))
                    .flatten();
                Ok(match was {
                    Some(was) if was != *net => {
                        format!("{reference}.{pin} is on {net} (was on {was})")
                    }
                    _ => format!("{reference}.{pin} is on {net}"),
                })
            }
            CircuitOp::Disconnect { reference, pin } => {
                let component = self.component(reference)?;
                let optional = kind_named(&component.kind)
                    .is_some_and(|known| known.optional_pins.contains(&pin.as_str()));
                if !component.pins.contains_key(pin) {
                    return Err(format!("{reference} has no pin \"{pin}\""));
                }
                // A pin the kind need not have goes; another stays, open.
                if optional {
                    component.pins.remove(pin);
                } else {
                    component.pins.insert(pin.clone(), None);
                }
                Ok(format!("{reference}.{pin} is not connected"))
            }
            CircuitOp::RenameNet { from, to, merge } => {
                name_for("a net", to)?;
                if !self.net_exists(from) {
                    return Err(format!("there is no net \"{from}\""));
                }
                if from == to {
                    return Err(format!("the net is already called {to}"));
                }
                let joins = self.net_exists(to);
                if joins && !*merge {
                    return Err(format!(
                        "there is already a net \"{to}\"; say merge to join the two"
                    ));
                }
                let rename = |net: &mut String| {
                    if net == from {
                        net.clone_from(to);
                    }
                };
                for component in &mut self.components {
                    component.pins.values_mut().flatten().for_each(rename);
                }
                for port in &mut self.ports {
                    rename(&mut port.net);
                }
                for probe in &mut self.probes {
                    probe.net.iter_mut().for_each(rename);
                    probe.minus.iter_mut().for_each(rename);
                }
                if let Some(at) = self.nets.iter().position(|net| net.name == *from) {
                    let old = self.nets.remove(at);
                    let had = self.nets.iter().any(|net| net.name == *to);
                    let new = self.net(to);
                    if !had {
                        new.class = old.class;
                    }
                    new.wires.extend(old.wires);
                    new.flags.extend(old.flags);
                }
                Ok(if joins {
                    format!("joined {from} into {to}")
                } else {
                    format!("renamed the net {from} to {to}")
                })
            }
            CircuitOp::NetClass { net, class } => {
                if !NET_CLASSES.contains(&class.as_str()) {
                    return Err(format!(
                        "\"{class}\" is not a class of net; use signal, supply or ground"
                    ));
                }
                if !self.net_exists(net) {
                    return Err(format!("there is no net \"{net}\""));
                }
                self.net(net).class.clone_from(class);
                Ok(format!("{net} is a {class} net"))
            }
            CircuitOp::Control {
                reference,
                name,
                setting,
            } => {
                let wanted = self.control_kind(reference)?;
                if let Some(setting) = setting {
                    match (wanted, setting) {
                        (ControlKind::Rotation, Setting::Rotation(turn))
                            if (0.0..=1.0).contains(turn) => {}
                        (ControlKind::Rotation, other) => {
                            return Err(format!(
                                "{other} is not a setting for {reference}; write a number from 0 to 1"
                            ));
                        }
                        (ControlKind::Positions(known), Setting::Position(position))
                            if known.contains(&position.as_str()) => {}
                        (ControlKind::Positions(known), other) => {
                            return Err(format!(
                                "{other} is not a position of {reference}; it has {}",
                                known.join(", ")
                            ));
                        }
                    }
                }
                let at = match self.controls.iter().position(|c| c.reference == *reference) {
                    Some(at) => at,
                    None => {
                        self.controls.push(Control {
                            reference: reference.clone(),
                            name: reference.clone(),
                            setting: match wanted {
                                ControlKind::Rotation => Setting::Rotation(0.5),
                                ControlKind::Positions(known) => {
                                    Setting::Position(known[0].to_owned())
                                }
                            },
                        });
                        self.controls.len() - 1
                    }
                };
                let control = &mut self.controls[at];
                if let Some(name) = name {
                    control.name.clone_from(name);
                }
                if let Some(setting) = setting {
                    control.setting = setting.clone();
                }
                Ok(format!(
                    "{reference} ({}) is at {}",
                    control.name,
                    match &control.setting {
                        Setting::Rotation(turn) => turn.to_string(),
                        Setting::Position(position) => position.clone(),
                    }
                ))
            }
            CircuitOp::RemoveControl { reference } => {
                let before = self.controls.len();
                self.controls
                    .retain(|control| control.reference != *reference);
                if self.controls.len() == before {
                    return Err(format!("there is no control for {reference}"));
                }
                Ok(format!("removed the control of {reference}"))
            }
            CircuitOp::AddProbe {
                name,
                net,
                minus,
                through,
                at,
            } => {
                name_for("a probe", name)?;
                if self.probes.iter().any(|probe| probe.name == *name) {
                    return Err(format!("there is already a probe {name}"));
                }
                let what = match (net, minus, through) {
                    (Some(net), minus, None) => {
                        for net in [Some(net), minus.as_ref()].into_iter().flatten() {
                            if !self.net_exists(net) {
                                return Err(format!("there is no net \"{net}\""));
                            }
                        }
                        match minus {
                            Some(minus) => format!("between {net} and {minus}"),
                            None => format!("on {net}"),
                        }
                    }
                    (None, None, Some(through)) => {
                        self.component(through)?;
                        format!("through {through}")
                    }
                    _ => {
                        return Err(
                            "a probe is on a net (with or without a minus net) or through a \
                             component, one or the other"
                                .to_owned(),
                        );
                    }
                };
                self.probes.push(Probe {
                    name: name.clone(),
                    net: net.clone(),
                    minus: minus.clone(),
                    through: through.clone(),
                    at: *at,
                });
                Ok(format!("added the probe {name} {what}"))
            }
            CircuitOp::RemoveProbe { name } => {
                let before = self.probes.len();
                self.probes.retain(|probe| probe.name != *name);
                if self.probes.len() == before {
                    return Err(format!("there is no probe {name}"));
                }
                Ok(format!("removed the probe {name}"))
            }
            CircuitOp::AddPort {
                name,
                kind,
                net,
                source,
                load,
                voltage,
                resistance,
                level,
                at,
                rot,
            } => {
                name_for("a port", name)?;
                name_for("a net", net)?;
                rotation(*rot)?;
                if !PORT_KINDS.contains(&kind.as_str()) {
                    return Err(format!(
                        "\"{kind}\" is not a kind of port; use input, output or supply"
                    ));
                }
                if self.ports.iter().any(|port| port.name == *name) {
                    return Err(format!("there is already a port {name}"));
                }
                self.ports.push(Port {
                    name: name.clone(),
                    kind: kind.clone(),
                    net: net.clone(),
                    source: source.clone(),
                    load: load.clone(),
                    voltage: voltage.clone(),
                    resistance: resistance.clone(),
                    level: level.clone(),
                    at: *at,
                    rot: *rot,
                });
                Ok(format!("added the {kind} {name} on {net}"))
            }
            CircuitOp::RemovePort { name } => {
                let before = self.ports.len();
                self.ports.retain(|port| port.name != *name);
                if self.ports.len() == before {
                    return Err(format!("there is no port {name}"));
                }
                Ok(format!("removed the port {name}"))
            }
            CircuitOp::AddStage { id, name, before } => {
                name_for("a stage", id)?;
                if self.stages.iter().any(|stage| stage.id == *id) {
                    return Err(format!("there is already a stage \"{id}\""));
                }
                let at = match before {
                    Some(before) => self
                        .stages
                        .iter()
                        .position(|stage| stage.id == *before)
                        .ok_or_else(|| format!("there is no stage \"{before}\""))?,
                    None => self.stages.len(),
                };
                let stage = Stage {
                    id: id.clone(),
                    name: name.clone(),
                };
                self.stages.insert(at, stage);
                Ok(format!("added the stage {name}"))
            }
            CircuitOp::RenameStage { id, name } => {
                self.has_stage(id)?;
                for stage in &mut self.stages {
                    if stage.id == *id {
                        stage.name.clone_from(name);
                    }
                }
                Ok(format!("the stage {id} is called {name}"))
            }
            CircuitOp::OrderStages { ids } => {
                let mut wanted = ids.clone();
                wanted.sort();
                let mut have: Vec<String> = self.stages.iter().map(|s| s.id.clone()).collect();
                have.sort();
                if wanted != have {
                    return Err(format!(
                        "name every stage once; the stages are {}",
                        self.stages
                            .iter()
                            .map(|s| s.id.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                self.stages
                    .sort_by_key(|stage| ids.iter().position(|id| *id == stage.id));
                Ok(format!("the stages are in the order {}", ids.join(", ")))
            }
            CircuitOp::RemoveStage { id } => {
                self.has_stage(id)?;
                self.stages.retain(|stage| stage.id != *id);
                let mut loose = 0;
                for component in &mut self.components {
                    if component.stage.as_deref() == Some(id) {
                        component.stage = None;
                        loose += 1;
                    }
                }
                Ok(match loose {
                    0 => format!("removed the stage {id}"),
                    1 => format!("removed the stage {id}; 1 component is now in no stage"),
                    n => format!("removed the stage {id}; {n} components are now in no stage"),
                })
            }
            CircuitOp::Move { item, at, .. } => {
                *self.place(item)?.0 = *at;
                Ok(match at {
                    Some(at) => format!("{item} is at {}", point(*at)),
                    None => format!("{item} has no place"),
                })
            }
            CircuitOp::Rotate { item, rot, .. } => {
                rotation(*rot)?;
                match self.place(item)?.1 {
                    Some(turn) => *turn = *rot,
                    None => return Err("a probe does not turn".to_owned()),
                }
                Ok(format!("{item} is turned {rot}"))
            }
            CircuitOp::Mirror {
                reference, mirror, ..
            } => {
                self.component(reference)?.mirror = *mirror;
                Ok(if *mirror {
                    format!("{reference} is mirrored")
                } else {
                    format!("{reference} is not mirrored")
                })
            }
            CircuitOp::Wire { net, wires, .. } => {
                name_for("a net", net)?;
                if !self.net_exists(net) {
                    return Err(format!("there is no net \"{net}\""));
                }
                for [x1, y1, x2, y2] in wires {
                    if (x1, y1) == (x2, y2) {
                        return Err(format!("a wire from {x1}, {y1} to itself has no length"));
                    }
                }
                let line = self.net(net);
                let mut drawn = 0;
                for wire in wires {
                    if !line.wires.contains(wire) {
                        line.wires.push(*wire);
                        drawn += 1;
                    }
                }
                Ok(format!("drew {drawn} of {net}'s wires"))
            }
            CircuitOp::Unwire { net, wires, .. } => {
                let Some(line) = self.nets.iter_mut().find(|line| line.name == *net) else {
                    return Err(format!("there is no net \"{net}\""));
                };
                for wire in wires {
                    if !line.wires.contains(wire) {
                        let [x1, y1, x2, y2] = wire;
                        return Err(format!("{net} has no wire from {x1}, {y1} to {x2}, {y2}"));
                    }
                }
                line.wires.retain(|wire| !wires.contains(wire));
                Ok(format!("took {} of {net}'s wires away", wires.len()))
            }
            CircuitOp::Flag { net, at, rot, .. } => {
                rotation(*rot)?;
                if !self.net_exists(net) {
                    return Err(format!("there is no net \"{net}\""));
                }
                let line = self.net(net);
                line.flags.retain(|flag| flag.at != *at);
                line.flags.push(Flag { at: *at, rot: *rot });
                Ok(format!("{net} is marked at {}", point(*at)))
            }
            CircuitOp::Unflag { net, at, .. } => {
                let Some(line) = self.nets.iter_mut().find(|line| line.name == *net) else {
                    return Err(format!("there is no net \"{net}\""));
                };
                let before = line.flags.len();
                line.flags.retain(|flag| flag.at != *at);
                if line.flags.len() == before {
                    return Err(format!("{net} has no mark at {}", point(*at)));
                }
                Ok(format!("{net} is no longer marked at {}", point(*at)))
            }
            CircuitOp::Place {
                reference,
                relation,
                of,
                gap,
                pin,
                faces,
                ..
            } => {
                let facing = match (pin, faces) {
                    (Some(pin), Some(faces)) => Some((pin.as_str(), faces.as_str())),
                    (None, None) => None,
                    _ => return Err("give both `pin` and `faces`, or neither".to_owned()),
                };
                crate::layout::place_beside(self, reference, relation, of, *gap, facing)
            }
            CircuitOp::Tidy { stage, .. } => crate::layout::tidy(self, stage.as_deref()),
            CircuitOp::Route { .. } => crate::layout::draw(self),
        }
    }

    /// Where a component, `port:NAME` or `probe:NAME` is placed, and how it
    /// is turned if it can be.
    fn place(&mut self, item: &str) -> Result<Placed<'_>, String> {
        if let Some(name) = item.strip_prefix("port:") {
            let port = self
                .ports
                .iter_mut()
                .find(|port| port.name == name)
                .ok_or_else(|| format!("there is no port {name}"))?;
            Ok((&mut port.at, Some(&mut port.rot)))
        } else if let Some(name) = item.strip_prefix("probe:") {
            let probe = self
                .probes
                .iter_mut()
                .find(|probe| probe.name == name)
                .ok_or_else(|| format!("there is no probe {name}"))?;
            Ok((&mut probe.at, None))
        } else {
            let component = self.component(item)?;
            Ok((&mut component.at, Some(&mut component.rot)))
        }
    }
}

fn known_kind(kind: &str) -> Result<&'static super::Kind, String> {
    kind_named(kind).ok_or_else(|| match closest_kind(kind) {
        Some(close) => format!("\"{kind}\" is not a kind of component; did you mean {close}?"),
        None => format!("\"{kind}\" is not a kind of component; `daudio circuit kinds` lists them"),
    })
}

fn has_pin(kind: &super::Kind, pin: &str) -> Result<(), String> {
    if kind.has_pin(pin) {
        return Ok(());
    }
    let mut pins: Vec<&str> = kind.pins.to_vec();
    pins.extend(kind.optional_pins);
    Err(format!(
        "{} has no pin \"{pin}\"; its pins are {}",
        kind.phrase,
        pins.join(", ")
    ))
}
