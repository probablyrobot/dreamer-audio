//! A change to a board.
//!
//! Like a circuit's, a board's changes are typed operations applied all
//! or none, each saying what it did. An operation refuses only what
//! cannot be carried out; what is merely unfinished stays in the list of
//! what is left. None of them touches the circuit: the parts and nets are
//! its to say.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::footprint::{By, USUAL_CAN_VOLTS, USUAL_FILM_VOLTS};
use super::left::{devices, nets};
use super::{
    Board, Footprint, Keepout, Key, OPTIONAL_RULES, Off, OffKey, Placed, Point, SIDES, Spacing,
    Track, Via, VoltsOf, WidthOf, Zone, enclosure_named, name_problem, rule_set_named, said,
    shipped_named,
};
use crate::bom::{POWER_MARGIN, VOLTAGE_MARGIN};
use crate::circuit::{Circuit, is_name};
use crate::parts::Part;
use crate::results::{OperatingPoint, eng};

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
    /// Says that a part or a port of the circuit is not on the board
    /// but on the chassis or a panel, each pin wired to a pad of the
    /// board on its net; or that a net is joined by wire and gets no
    /// copper. Exactly one of `ref`, `port` and `net`. A part or a port
    /// gives up its footprint and its place.
    Off {
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        reference: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        net: Option<String>,
        /// Where it is, in a few words; not given, as it was.
        #[serde(rename = "where", default, skip_serializing_if = "Option::is_none")]
        place: Option<String>,
        /// The pad a pin's wire goes to, where its net has more than
        /// one: `V1a.p` (or `p` where the case has one section) to a
        /// pad's name, or to `port:NAME`. The ones not given stay.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        to: BTreeMap<String, String>,
    },
    /// Says that a part, a port or a net is on the board after all.
    On {
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        reference: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        net: Option<String>,
    },
    /// Takes off the board everything the circuit no longer has, and the
    /// copper on nets it no longer has.
    Prune {},
    /// Adds a footprint of the board's own, or replaces it.
    Import { footprint: Footprint },
    /// Takes one of the board's own footprints away, if nothing uses it.
    Unimport { name: String },
    /// Puts something at a place: where its footprint's middle is.
    Place {
        #[serde(flatten)]
        what: What,
        /// Where its middle is; or, on a stripboard, `hole`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Point>,
        /// The hole its first lead goes in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hole: Option<[u16; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rot: Option<u16>,
    },
    /// Turns something to so many degrees, counter-clockwise seen from
    /// its side.
    Turn {
        #[serde(flatten)]
        what: What,
        rot: u16,
    },
    /// Puts something on the other side of the board, where it is.
    Flip {
        #[serde(flatten)]
        what: What,
    },
    /// Moves things together, by so much across and down.
    Move { things: Vec<String>, by: Point },
    /// Puts things in one `row` (the same height) or one `column`: the
    /// first's, or the one said.
    Align {
        things: Vec<String>,
        along: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<i32>,
    },
    /// Keeps things where they are when everything is placed; or, with
    /// `locked` false, lets them go.
    Lock {
        things: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        locked: Option<bool>,
    },
    /// Takes things' places away.
    Unplace { things: Vec<String> },
    /// Places everything that is not locked.
    PlaceAll {},
    /// The enclosure the board is for, which gives it its outline; or
    /// none. `project` is the project's own box: where the project is
    /// kept it is answered with an `outline` of the room that box
    /// leaves, since a board alone knows nothing of it.
    Enclosure {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// An area nothing is to be placed in; with no area, takes the one of
    /// that name away.
    Keepout {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        area: Option<[i32; 4]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
        /// Whether a pour is held back from it too; as it was where
        /// this is not said, and not for a new one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        no_pour: Option<bool>,
    },
    /// The net a part's own metal is on: its body, the screws in its
    /// mounting holes, its lugs. With no net, the chassis's, which is
    /// what it is taken to be on where nothing says.
    Metal {
        #[serde(flatten)]
        what: What,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        net: Option<String>,
    },
    /// A hole for a screw or a standoff at a place, or another size for
    /// the one there; with no `drill`, takes the one there away.
    Hole {
        at: Point,
        /// Its diameter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        drill: Option<i32>,
        /// Whether its wall is plated; not given, as it was, or not.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plated: Option<bool>,
        /// How far about its edge no copper is to come; not given, as
        /// it was, or nothing more than the rules ask.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clear: Option<i32>,
    },
    /// Words printed on a side at a place, or other words for the ones
    /// there; with no `text`, takes the ones there away.
    Text {
        at: Point,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        /// `front` unless said.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side: Option<String>,
        /// The height of a capital; not given, as it was, or 1 mm.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rot: Option<u16>,
    },
    /// Copper between pads of one net: from one pad to another, by a
    /// way that is looked for; or along the points said, on a layer.
    Route {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        net: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        points: Option<Vec<Point>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<i32>,
    },
    /// Takes the tracks and vias of a net away, or of every net.
    Unroute {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        net: Option<String>,
    },
    /// A plated hole that joins every layer, on a net.
    Via {
        net: String,
        at: Point,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        drill: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<i32>,
    },
    /// A layer poured with a net's copper: inside the corners said, or
    /// over the whole board.
    Zone {
        net: String,
        layer: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outline: Option<Vec<Point>>,
    },
    /// Takes a net's pour away, on a layer or on all.
    Unzone {
        net: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
    },
    /// The width the tracks of a net, or of every net of a class, are to
    /// have; with no width, the usual again.
    Width {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        net: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        class: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<i32>,
    },
    /// What a net is at, where the circuit does not say it: copper is
    /// spaced for it. With `ac` it is the root mean square of an
    /// alternating voltage, and the net is taken by its peak. With no
    /// `volts`, nothing is said of the net again.
    Volts {
        net: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        volts: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ac: Option<bool>,
    },
    /// A table of the spacing a voltage asks, held beside the tool's
    /// own: `rows` are up to so many volts, so many micrometres. With
    /// neither a name nor rows, the table is taken away.
    Spacing {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<Vec<[i32; 2]>>,
    },
    /// The rule set the board is held to, and the optional rules it asks
    /// for.
    Rules {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        set: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        also: Option<Vec<String>>,
    },
    /// Routes every connection that is not made, on the front and the
    /// back.
    RouteAll {},
    /// Makes the board a stripboard of so many holes across and down,
    /// its strips running `across` or `down`; with no size, a printed
    /// board again.
    Strips {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        across: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        down: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<String>,
    },
    /// Cuts the strip at a hole; or, with `mend`, takes the cut away.
    Cut {
        at: [u16; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mend: Option<bool>,
    },
    /// A wire from one hole to another; or, with `remove`, takes it
    /// away.
    Link {
        from: [u16; 2],
        to: [u16; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remove: Option<bool>,
    },
    /// Lays the whole circuit out on stripboard.
    StripAll {},
}

pub const OP_NAMES: [&str; 38] = [
    "fill",
    "footprint",
    "outline",
    "layers",
    "pad",
    "forget",
    "off",
    "on",
    "prune",
    "import",
    "unimport",
    "place",
    "turn",
    "flip",
    "move",
    "align",
    "lock",
    "unplace",
    "place_all",
    "enclosure",
    "keepout",
    "metal",
    "hole",
    "text",
    "route",
    "unroute",
    "via",
    "zone",
    "unzone",
    "width",
    "volts",
    "spacing",
    "rules",
    "route_all",
    "strips",
    "cut",
    "link",
    "strip_all",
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
            Self::Off { .. } => "off",
            Self::On { .. } => "on",
            Self::Prune {} => "prune",
            Self::Import { .. } => "import",
            Self::Unimport { .. } => "unimport",
            Self::Place { .. } => "place",
            Self::Turn { .. } => "turn",
            Self::Flip { .. } => "flip",
            Self::Move { .. } => "move",
            Self::Align { .. } => "align",
            Self::Lock { .. } => "lock",
            Self::Unplace { .. } => "unplace",
            Self::PlaceAll {} => "place_all",
            Self::Enclosure { .. } => "enclosure",
            Self::Keepout { .. } => "keepout",
            Self::Metal { .. } => "metal",
            Self::Hole { .. } => "hole",
            Self::Text { .. } => "text",
            Self::Route { .. } => "route",
            Self::Unroute { .. } => "unroute",
            Self::Via { .. } => "via",
            Self::Zone { .. } => "zone",
            Self::Unzone { .. } => "unzone",
            Self::Width { .. } => "width",
            Self::Volts { .. } => "volts",
            Self::Spacing { .. } => "spacing",
            Self::Rules { .. } => "rules",
            Self::RouteAll {} => "route_all",
            Self::Strips { .. } => "strips",
            Self::Cut { .. } => "cut",
            Self::Link { .. } => "link",
            Self::StripAll {} => "strip_all",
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

/// Where a thing is, in words: `at 12, 9 mm on the back, turned 90°`.
fn where_said(placed: &Placed) -> String {
    let Some(at) = placed.at else {
        return "not placed".to_owned();
    };
    let mut text = format!(
        "at {}, {}",
        said(at[0]).trim_end_matches(" mm"),
        said(at[1])
    );
    if placed.side != "front" {
        text.push_str(&format!(" on the {}", placed.side));
    }
    if placed.rot != 0 {
        text.push_str(&format!(", turned {}°", placed.rot));
    }
    text
}

fn count_said(count: usize) -> String {
    if count == 1 {
        "1 thing is".to_owned()
    } else {
        format!("{count} things are")
    }
}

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
        metal: None,
    }
}

/// What an `off` or an `on` is about, or why it names nothing.
fn off_key<'a>(
    reference: &'a Option<String>,
    port: &'a Option<String>,
    net: &'a Option<String>,
) -> Result<OffKey<'a>, String> {
    match (reference, port, net) {
        (Some(reference), None, None) => Ok(OffKey::Part(reference)),
        (None, Some(port), None) => Ok(OffKey::Port(port)),
        (None, None, Some(net)) => Ok(OffKey::Net(net)),
        _ => Err("say what with exactly one of `ref`, `port` and `net`".to_owned()),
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

    /// Where in `parts` the thing a command names is, or why not.
    fn index_of(&self, key: Key<'_>) -> Result<usize, String> {
        self.parts
            .iter()
            .position(|placed| placed.key() == Some(key))
            .ok_or_else(|| format!("{key} is not on the board"))
    }

    /// Where in `parts` each of the things named is, each once.
    fn indexes_of(&self, things: &[String]) -> Result<Vec<usize>, String> {
        if things.is_empty() {
            return Err("say which things: R1, port:in, pad:gnd".to_owned());
        }
        let mut indexes = Vec::new();
        for thing in things {
            let what = What::parse(thing.trim());
            let index = self.index_of(what.key()?)?;
            if !indexes.contains(&index) {
                indexes.push(index);
            }
        }
        Ok(indexes)
    }

    fn apply(
        &mut self,
        op: &BoardOp,
        circuit: &Circuit,
        catalogue: &[Part],
        rest: Option<&OperatingPoint>,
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
                // What a size was chosen by where no record says: the
                // run at rest, or with none a usual of ours.
                let mut by_run: Vec<String> = Vec::new();
                let mut by_usual: Vec<String> = Vec::new();
                let mut capacitors = false;
                let mut at_least = 0;
                for device in devices(circuit) {
                    let key = Key::Part(&device.reference);
                    if self.placed(key).is_some() || self.is_off(OffKey::Part(&device.reference)) {
                        continue;
                    }
                    let (footprint, by) =
                        device.chosen(circuit, catalogue, rest).ok_or_else(|| {
                            format!("{} is of a kind that has no footprint", device.said())
                        })?;
                    self.parts.push(new(key, None, footprint));
                    changes.push(format!("{} has the footprint {footprint}", device.said()));
                    match by {
                        By::Run(needs, unit) => {
                            by_run.push(format!("{} for {}", device.reference, eng(needs, unit)));
                        }
                        By::Usual(takes, unit) => {
                            capacitors |= unit == "V";
                            by_usual.push(format!("{} for {}", device.reference, eng(takes, unit)));
                        }
                        By::Least(..) => at_least += 1,
                        By::Record | By::Kind => {}
                    }
                }
                if at_least > 0 {
                    changes.push(format!(
                        "{at_least} with no rating on record {} asked no more by the run at rest \
                         than the least of {} kind, and {} that",
                        if at_least == 1 { "is" } else { "are" },
                        if at_least == 1 { "its" } else { "their" },
                        if at_least == 1 { "has" } else { "have" },
                    ));
                }
                if !by_run.is_empty() {
                    changes.push(format!(
                        "sized by the run at rest, with the bill of materials' room ({VOLTAGE_MARGIN} \
                         times a voltage, {POWER_MARGIN} times a dissipation), where no part's \
                         record says: {}",
                        by_run.join(", ")
                    ));
                }
                if !by_usual.is_empty() {
                    changes.push(format!(
                        "sized by the usual, ours, where no part's record says and {}: {}{}. \
                         Choose a part, say a footprint, or see `faults` hold them to a run",
                        if rest.is_some() {
                            "the run at rest has nothing of it"
                        } else {
                            "no run at rest was given"
                        },
                        by_usual.join(", "),
                        if capacitors {
                            format!(
                                "; a capacitor's is half again what the supplies give and at \
                                 least {USUAL_CAN_VOLTS} V for a can, {USUAL_FILM_VOLTS} V for a \
                                 film one"
                            )
                        } else {
                            String::new()
                        }
                    ));
                }
                for port in &circuit.ports {
                    let key = Key::Port(&port.name);
                    if self.placed(key).is_none() && !self.is_off(OffKey::Port(&port.name)) {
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
                let away = match key {
                    Key::Part(reference) => self.is_off(OffKey::Part(reference)),
                    Key::Port(name) => self.is_off(OffKey::Port(name)),
                    Key::Pad(_) => false,
                };
                if away {
                    return Err(format!(
                        "{key} is said to be off the board, where it has no footprint: `on` \
                         puts it back"
                    ));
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
                         take it out of the circuit first, or say with `off` that it is on the \
                         chassis"
                    ));
                }
                self.parts.retain(|placed| placed.key() != Some(key));
                changes.push(format!("{key} is off the board"));
            }
            BoardOp::Off {
                reference,
                port,
                net,
                place,
                to,
            } => {
                let key = off_key(reference, port, net)?;
                let all = devices(circuit);
                // The pins it has, each with its net, as `to` names them.
                let pins: Vec<(String, Option<&str>)> = match key {
                    OffKey::Part(name) => {
                        let device = all
                            .iter()
                            .find(|device| device.reference == name)
                            .ok_or_else(|| format!("the circuit has no part `{name}`"))?;
                        device
                            .components
                            .iter()
                            .flat_map(|component| {
                                component.pins.iter().map(|(pin, net)| {
                                    (format!("{}.{pin}", component.reference), net.as_deref())
                                })
                            })
                            .collect()
                    }
                    OffKey::Port(name) => {
                        let port = circuit
                            .ports
                            .iter()
                            .find(|port| port.name == name)
                            .ok_or_else(|| format!("the circuit has no port `{name}`"))?;
                        vec![(name.to_owned(), Some(port.net.as_str()))]
                    }
                    OffKey::Net(name) => {
                        if !nets(circuit).contains(name) {
                            return Err(format!("the circuit has no net `{name}`"));
                        }
                        if !to.is_empty() {
                            return Err(
                                "a net has no pins to say a pad for: `to` is a part's or a port's"
                                    .to_owned(),
                            );
                        }
                        Vec::new()
                    }
                };
                if let Some(place) = place
                    && (place.len() > 80 || place.chars().any(char::is_control))
                {
                    return Err("where it is is one line of at most 80 characters".to_owned());
                }
                // Each pad said is one the board has, on the pin's net.
                let mut said: BTreeMap<String, String> = BTreeMap::new();
                for (pin, pad) in to {
                    let found: Vec<&(String, Option<&str>)> = pins
                        .iter()
                        .filter(|(known, _)| {
                            known == pin
                                || known.split_once('.').is_some_and(|(_, short)| short == pin)
                        })
                        .collect();
                    let [(pin, on)] = found.as_slice() else {
                        return Err(if found.is_empty() {
                            format!(
                                "{key} has no pin `{pin}`: it has {}",
                                pins.iter()
                                    .map(|(pin, _)| pin.as_str())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        } else {
                            format!(
                                "{key} has more than one pin `{pin}`: say which section's, as \
                                 in {}",
                                found[0].0
                            )
                        });
                    };
                    let Some(on) = on else {
                        return Err(format!("{pin} is on no net, and has no wire"));
                    };
                    let (wanted, its_net) = match pad.strip_prefix("port:") {
                        Some(port) => (
                            Key::Port(port),
                            circuit
                                .ports
                                .iter()
                                .find(|known| known.name == port)
                                .map(|known| known.net.as_str()),
                        ),
                        None => (
                            Key::Pad(pad),
                            self.placed(Key::Pad(pad))
                                .and_then(|placed| placed.net.as_deref()),
                        ),
                    };
                    if self.placed(wanted).is_none() {
                        return Err(format!("{wanted} is not on the board"));
                    }
                    if its_net != Some(on) {
                        return Err(format!(
                            "{wanted} is on net {}, and {pin} is on {on}",
                            its_net.unwrap_or_default()
                        ));
                    }
                    said.insert(pin.clone(), pad.clone());
                }
                // It gives up its footprint and its place.
                let on_board = match key {
                    OffKey::Part(name) => Some(Key::Part(name)),
                    OffKey::Port(name) => Some(Key::Port(name)),
                    OffKey::Net(_) => None,
                };
                let had = on_board.and_then(|on_board| {
                    let index = self
                        .parts
                        .iter()
                        .position(|placed| placed.key() == Some(on_board))?;
                    Some(self.parts.remove(index))
                });
                let before = self.off.iter().find(|off| off.key() == Some(key)).cloned();
                let mut now = before.clone().unwrap_or_else(|| Off {
                    reference: reference.clone(),
                    port: port.clone(),
                    net: net.clone(),
                    place: String::new(),
                    to: BTreeMap::new(),
                });
                if let Some(place) = place {
                    now.place = place.trim().to_owned();
                }
                now.to.extend(said);
                if before.as_ref() != Some(&now) || had.is_some() {
                    changes.push(match (key, &had) {
                        (OffKey::Net(name), _) => format!(
                            "net {name} is wired {}: it gets no copper, and what is there stays",
                            now.place_said()
                        ),
                        (_, Some(had)) => format!(
                            "{key} is {} (it had the footprint {}, {})",
                            now.place_said(),
                            had.footprint,
                            where_said(had)
                        ),
                        (_, None) => format!("{key} is {}", now.place_said()),
                    });
                    self.off.retain(|off| off.key() != Some(key));
                    self.off.push(now);
                    let of = key.to_string();
                    changes.extend(
                        self.off_wires(circuit)
                            .into_iter()
                            .filter(|wire| wire.of == of)
                            .map(|wire| wire.text),
                    );
                }
            }
            BoardOp::On {
                reference,
                port,
                net,
            } => {
                let key = off_key(reference, port, net)?;
                if !self.is_off(key) {
                    return Err(format!("{key} is not said to be off the board"));
                }
                self.off.retain(|off| off.key() != Some(key));
                changes.push(match key {
                    OffKey::Net(name) => format!("net {name} is the board's to join again"),
                    _ => format!("{key} is on the board again: `fill` gives it a footprint"),
                });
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
                let all = devices(circuit);
                for known in std::mem::take(&mut self.rules.volts) {
                    if nets.contains(known.net.as_str()) {
                        self.rules.volts.push(known);
                    } else {
                        changes.push(format!(
                            "what {} is at is forgotten: the circuit has no such net",
                            known.net
                        ));
                    }
                }
                let before = self.off.len();
                self.off.retain(|off| match off.key() {
                    Some(OffKey::Part(name)) => all.iter().any(|device| device.reference == name),
                    Some(OffKey::Port(name)) => circuit.ports.iter().any(|port| port.name == name),
                    Some(OffKey::Net(name)) => nets.contains(name),
                    None => true,
                });
                let count = before - self.off.len();
                if count > 0 {
                    changes.push(format!(
                        "{count} thing{} said to be off the board, which the circuit no longer \
                         has, {} forgotten",
                        if count == 1 { "" } else { "s" },
                        if count == 1 { "is" } else { "are" }
                    ));
                }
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
            BoardOp::Place {
                what,
                at,
                hole,
                side,
                rot,
            } => {
                let key = what.key()?;
                let index = self.index_of(key)?;
                let at = match (at, hole) {
                    (Some(at), None) => *at,
                    (None, Some(hole)) => {
                        let Some(strips) = &self.strips else {
                            return Err(
                                "only a stripboard has holes to place by: say `at`".to_owned()
                            );
                        };
                        if !(1..=strips.across).contains(&hole[0])
                            || !(1..=strips.down).contains(&hole[1])
                        {
                            return Err(format!(
                                "the board has no hole {}: it is {} across and {} down",
                                super::hole_said(*hole),
                                strips.across,
                                strips.down
                            ));
                        }
                        // As it will lie, with its first lead in the hole.
                        let mut lying = self.parts[index].clone();
                        lying.at = Some([0, 0]);
                        if let Some(side) = side {
                            lying.side.clone_from(side);
                        }
                        if let Some(rot) = rot.filter(|rot| *rot < 360) {
                            lying.rot = rot;
                        }
                        let first = self
                            .footprint(&lying.footprint)
                            .and_then(|footprint| footprint.pads.first())
                            .and_then(|pad| lying.point(pad.at))
                            .ok_or_else(|| format!("{key} has no footprint with a lead"))?;
                        let middle = super::Strips::at(*hole);
                        [middle[0] - first[0], middle[1] - first[1]]
                    }
                    _ => {
                        return Err(
                            "a place is `at` a point or in a `hole`, one of the two".to_owned()
                        );
                    }
                };
                let at = &at;
                if at.iter().any(|value| value.abs() > 2_000_000) {
                    return Err("a place is within two metres of the origin".to_owned());
                }
                if let Some(side) = side
                    && !SIDES.contains(&side.as_str())
                {
                    return Err(format!("a side is front or back, not `{side}`"));
                }
                if rot.is_some_and(|rot| rot >= 360) {
                    return Err("a turn is from 0 to 359 degrees".to_owned());
                }
                let placed = &mut self.parts[index];
                let before = placed.clone();
                placed.at = Some(*at);
                if let Some(side) = side {
                    placed.side.clone_from(side);
                }
                if let Some(rot) = rot {
                    placed.rot = *rot;
                }
                if *placed != before {
                    changes.push(format!("{key} is {}", where_said(placed)));
                }
            }
            BoardOp::Turn { what, rot } => {
                let key = what.key()?;
                let index = self.index_of(key)?;
                if *rot >= 360 {
                    return Err("a turn is from 0 to 359 degrees".to_owned());
                }
                if self.parts[index].rot != *rot {
                    self.parts[index].rot = *rot;
                    changes.push(format!("{key} is turned to {rot}°"));
                }
            }
            BoardOp::Flip { what } => {
                let key = what.key()?;
                let index = self.index_of(key)?;
                let placed = &mut self.parts[index];
                placed.side = if placed.side == "back" {
                    "front"
                } else {
                    "back"
                }
                .to_owned();
                changes.push(format!("{key} is on the {}", placed.side));
            }
            BoardOp::Move { things, by } => {
                let indexes = self.indexes_of(things)?;
                if by.iter().any(|value| value.abs() > 2_000_000) {
                    return Err("that is farther than any board goes".to_owned());
                }
                for index in &indexes {
                    if self.parts[*index].at.is_none() {
                        return Err(format!(
                            "{} has no place to move from",
                            self.parts[*index].key().expect("found by its key")
                        ));
                    }
                }
                if *by != [0, 0] {
                    for index in &indexes {
                        let placed = &mut self.parts[*index];
                        placed.at = placed.at.map(|at| [at[0] + by[0], at[1] + by[1]]);
                    }
                    changes.push(format!(
                        "{} moved by {}, {}",
                        count_said(indexes.len()),
                        said(by[0]).trim_end_matches(" mm"),
                        said(by[1])
                    ));
                }
            }
            BoardOp::Align { things, along, at } => {
                let indexes = self.indexes_of(things)?;
                let axis = match along.as_str() {
                    "row" => 1,
                    "column" => 0,
                    other => {
                        return Err(format!(
                            "things are put in a row or a column, not `{other}`"
                        ));
                    }
                };
                for index in &indexes {
                    if self.parts[*index].at.is_none() {
                        return Err(format!(
                            "{} has no place yet",
                            self.parts[*index].key().expect("found by its key")
                        ));
                    }
                }
                let line = at.unwrap_or_else(|| self.parts[indexes[0]].at.expect("checked")[axis]);
                let mut moved = 0;
                for index in &indexes {
                    let placed = &mut self.parts[*index];
                    let mut place = placed.at.expect("checked");
                    if place[axis] != line {
                        place[axis] = line;
                        placed.at = Some(place);
                        moved += 1;
                    }
                }
                if moved > 0 {
                    changes.push(format!(
                        "{} in one {along}, at {} {}",
                        count_said(indexes.len()),
                        if axis == 1 { "y" } else { "x" },
                        said(line)
                    ));
                }
            }
            BoardOp::Lock { things, locked } => {
                let indexes = self.indexes_of(things)?;
                let locked = locked.unwrap_or(true);
                let mut changed = Vec::new();
                for index in indexes {
                    let placed = &mut self.parts[index];
                    if placed.locked != locked {
                        placed.locked = locked;
                        changed.push(placed.key().expect("found by its key").to_string());
                    }
                }
                if !changed.is_empty() {
                    changes.push(format!(
                        "{} {}",
                        changed.join(", "),
                        match (locked, changed.len()) {
                            (true, 1) => "stays where it is",
                            (true, _) => "stay where they are",
                            (false, 1) => "can be placed again",
                            (false, _) => "can be placed again",
                        }
                    ));
                }
            }
            BoardOp::Unplace { things } => {
                let indexes = self.indexes_of(things)?;
                let mut changed = Vec::new();
                for index in indexes {
                    let placed = &mut self.parts[index];
                    if placed.at.take().is_some() {
                        changed.push(placed.key().expect("found by its key").to_string());
                    }
                }
                if !changed.is_empty() {
                    changes.push(format!(
                        "{} {} no place",
                        changed.join(", "),
                        if changed.len() == 1 { "has" } else { "have" }
                    ));
                }
            }
            BoardOp::PlaceAll {} => {
                if self.strips.is_some() {
                    return Err(
                        "a stripboard's parts go in holes: `strip_all` lays it out".to_owned()
                    );
                }
                let before = self.parts.clone();
                let said = self.place_all(circuit);
                if self.parts != before {
                    changes.extend(said);
                }
            }
            BoardOp::Enclosure { name } => match name {
                None => {
                    if let Some(had) = self.enclosure.take() {
                        changes.push(format!(
                            "the board is for no enclosure (it was for the {had})"
                        ));
                    }
                }
                Some(name) => {
                    if self.strips.is_some() {
                        return Err(
                            "a stripboard is cut to its circuit, not to a box: it takes no \
                             enclosure"
                                .to_owned(),
                        );
                    }
                    if name.eq_ignore_ascii_case("project") {
                        return Err(
                            "the project's own box is not known here: its room is taken \
                             where the project is kept, by `daudio board enclosure project` \
                             or the tool `board_edit`"
                                .to_owned(),
                        );
                    }
                    let known = enclosure_named(name).ok_or_else(|| {
                        format!(
                            "there is no enclosure `{name}`: `daudio board enclosures` lists them"
                        )
                    })?;
                    let [wide, tall] = known.board;
                    let outline = vec![[0, 0], [wide, 0], [wide, tall], [0, tall]];
                    if self.enclosure.as_deref() != Some(known.name) || self.outline != outline {
                        self.enclosure = Some(known.name.to_owned());
                        self.outline = outline;
                        changes.push(format!(
                            "the board is for the {}: {} by {}, its controls on the back, {} across",
                            known.name,
                            said(wide).trim_end_matches(" mm"),
                            said(tall),
                            known
                                .controls(8)
                                .iter()
                                .filter(|hole| hole[1] == known.controls(8)[0][1])
                                .count()
                        ));
                    }
                }
            },
            BoardOp::Metal { what, net } => {
                let index = self.index_of(what.key()?)?;
                let name = self.parts[index]
                    .key()
                    .map_or_else(String::new, |key| key.to_string());
                let has = self
                    .footprint(&self.parts[index].footprint)
                    .is_some_and(|footprint| {
                        !footprint.metal.is_empty() || !footprint.holes.is_empty()
                    });
                if !has {
                    return Err(format!(
                        "{name} has the footprint {}, which has no metal that is not a pad: no \
                         body of metal and no mounting hole",
                        self.parts[index].footprint
                    ));
                }
                if let Some(net) = net
                    && !super::left::nets(circuit).contains(&net.as_str())
                {
                    return Err(format!("the circuit has no net `{net}`"));
                }
                if &self.parts[index].metal != net {
                    self.parts[index].metal.clone_from(net);
                    changes.push(match net {
                        Some(net) => format!(
                            "the metal of {name} (its body, its mounting holes' screws, its \
                             lugs) is on {net}"
                        ),
                        None => format!(
                            "the metal of {name} is taken to be on the chassis, at the ground's"
                        ),
                    });
                }
            }
            BoardOp::Keepout {
                name,
                area,
                why,
                no_pour,
            } => {
                if !is_name(name) {
                    return Err(format!("`{name}` is not a name for a keep-out"));
                }
                let known = self
                    .keepouts
                    .iter()
                    .position(|keepout| &keepout.name == name);
                match (area, known) {
                    (None, None) => {
                        return Err(format!("there is no keep-out `{name}`"));
                    }
                    (None, Some(known)) => {
                        self.keepouts.remove(known);
                        changes.push(format!("the keep-out {name} is gone"));
                    }
                    (Some(area), known) => {
                        let [l, t, r, b] = *area;
                        let wanted = Keepout {
                            name: name.clone(),
                            area: [l.min(r), t.min(b), l.max(r), t.max(b)],
                            why: why.clone().unwrap_or_else(|| {
                                known
                                    .map_or(String::new(), |known| self.keepouts[known].why.clone())
                            }),
                            no_pour: no_pour.unwrap_or_else(|| {
                                known.is_some_and(|known| self.keepouts[known].no_pour)
                            }),
                        };
                        let mut tried = Self::empty();
                        tried.keepouts.push(wanted.clone());
                        if let Some(problem) = tried.problems().into_iter().next() {
                            return Err(problem.message);
                        }
                        if known.is_none_or(|known| self.keepouts[known] != wanted) {
                            let [l, t, r, b] = wanted.area;
                            changes.push(format!(
                                "nothing is to be placed in {name}{}: {} by {} at {}, {}{}",
                                if wanted.no_pour {
                                    ", and no pour comes into it"
                                } else {
                                    ""
                                },
                                said(r - l).trim_end_matches(" mm"),
                                said(b - t),
                                said(l).trim_end_matches(" mm"),
                                said(t),
                                if wanted.why.is_empty() {
                                    String::new()
                                } else {
                                    format!(" ({})", wanted.why)
                                }
                            ));
                            match known {
                                Some(known) => self.keepouts[known] = wanted,
                                None => self.keepouts.push(wanted),
                            }
                        }
                    }
                }
            }
            BoardOp::Hole {
                at,
                drill,
                plated,
                clear,
            } => {
                let place = format!("{}, {}", said(at[0]).trim_end_matches(" mm"), said(at[1]));
                let known = self.holes.iter().position(|hole| hole.at == *at);
                match (drill, known) {
                    (None, None) => return Err(format!("there is no hole at {place}")),
                    (None, Some(known)) => {
                        if plated.is_some() || clear.is_some() {
                            return Err(
                                "say the hole's `drill` with what else it is to be".to_owned()
                            );
                        }
                        self.holes.remove(known);
                        changes.push(format!("the hole at {place} is gone"));
                    }
                    (Some(drill), known) => {
                        if self.strips.is_some() {
                            return Err(
                                "a stripboard's holes are its own: drill one by hand".to_owned()
                            );
                        }
                        let before = known.map(|known| self.holes[known].clone());
                        let wanted = super::Hole {
                            at: *at,
                            drill: *drill,
                            plated: plated
                                .or(before.as_ref().map(|hole| hole.plated))
                                .unwrap_or(false),
                            clear: clear
                                .or(before.as_ref().map(|hole| hole.clear))
                                .unwrap_or(0),
                        };
                        let mut tried = Self::empty();
                        tried.holes.push(wanted.clone());
                        if let Some(problem) = tried.problems().into_iter().next() {
                            return Err(problem.message);
                        }
                        if before.as_ref() != Some(&wanted) {
                            changes.push(format!(
                                "a hole of {} at {place}, {}{}",
                                said(wanted.drill),
                                if wanted.plated {
                                    "plated"
                                } else {
                                    "not plated"
                                },
                                if wanted.clear > 0 {
                                    format!(
                                        ", with {} about it kept clear of copper",
                                        said(wanted.clear)
                                    )
                                } else {
                                    String::new()
                                }
                            ));
                            match known {
                                Some(known) => self.holes[known] = wanted,
                                None => self.holes.push(wanted),
                            }
                        }
                    }
                }
            }
            BoardOp::Text {
                at,
                text,
                side,
                size,
                rot,
            } => {
                let side = side.as_deref().unwrap_or("front");
                if !SIDES.contains(&side) {
                    return Err(format!("`{side}` is not a side; `front` or `back`"));
                }
                let place = format!(
                    "{}, {} on the {side}",
                    said(at[0]).trim_end_matches(" mm"),
                    said(at[1])
                );
                let known = self
                    .texts
                    .iter()
                    .position(|known| known.at == *at && known.side == side);
                match (text, known) {
                    (None, None) => return Err(format!("there are no words at {place}")),
                    (None, Some(known)) => {
                        let gone = self.texts.remove(known);
                        changes.push(format!("`{}` at {place} is gone", gone.text));
                    }
                    (Some(text), known) => {
                        if self.strips.is_some() {
                            return Err("a stripboard has nothing printed on it".to_owned());
                        }
                        let before = known.map(|known| self.texts[known].clone());
                        let wanted = super::Text {
                            text: text.trim().to_owned(),
                            at: *at,
                            side: side.to_owned(),
                            size: size
                                .or(before.as_ref().map(|known| known.size))
                                .unwrap_or(super::PRINT_TALL),
                            rot: rot.or(before.as_ref().map(|known| known.rot)).unwrap_or(0),
                        };
                        let mut tried = Self::empty();
                        tried.texts.push(wanted.clone());
                        if let Some(problem) = tried.problems().into_iter().next() {
                            return Err(problem.message);
                        }
                        if before.as_ref() != Some(&wanted) {
                            changes.push(format!(
                                "`{}` is printed at {place}, {} tall{}",
                                wanted.text,
                                said(wanted.size),
                                if wanted.rot == 0 {
                                    String::new()
                                } else {
                                    format!(", turned {}°", wanted.rot)
                                }
                            ));
                            match known {
                                Some(known) => self.texts[known] = wanted,
                                None => self.texts.push(wanted),
                            }
                        }
                    }
                }
            }
            BoardOp::Route { .. } | BoardOp::Via { .. } | BoardOp::Zone { .. }
                if self.strips.is_some() =>
            {
                return Err(
                    "a stripboard has no tracks, vias or pours: cuts and links connect it"
                        .to_owned(),
                );
            }
            BoardOp::Route {
                from,
                to,
                net,
                layer,
                points,
                width,
            } => {
                if let Some(width) = width
                    && !(50..=20_000).contains(width)
                {
                    return Err("a track is from 0.05 to 20 mm wide".to_owned());
                }
                match (from, to, points) {
                    (Some(from), Some(to), None) => {
                        if net.is_some() || layer.is_some() {
                            return Err(
                                "from one pad to another the way is looked for: say no net and \
                                 no layer"
                                    .to_owned(),
                            );
                        }
                        changes
                            .push(self.route_between(circuit, catalogue, from, to, *width, rest)?);
                    }
                    (None, None, Some(points)) => {
                        let (Some(net), Some(layer)) = (net, layer) else {
                            return Err(
                                "a track along points says its net and its layer".to_owned()
                            );
                        };
                        if !nets(circuit).contains(net.as_str()) {
                            return Err(format!("the circuit has no net `{net}`"));
                        }
                        let track = Track {
                            net: net.clone(),
                            layer: layer.clone(),
                            width: width.unwrap_or_else(|| self.width_of(circuit, net)),
                            points: points.clone(),
                        };
                        let mut tried = Self::empty();
                        tried.layers = self.layers;
                        tried.tracks.push(track.clone());
                        if let Some(problem) = tried.problems().into_iter().next() {
                            return Err(problem.message);
                        }
                        if !self.tracks.contains(&track) {
                            changes.push(format!(
                                "a track of {net} on the {layer}, {} wide, through {} points",
                                said(track.width),
                                track.points.len()
                            ));
                            self.tracks.push(track);
                        }
                    }
                    _ => {
                        return Err(
                            "a route is from one pad to another (`from`, `to`), or along `points` \
                             on a `layer` for a `net`"
                                .to_owned(),
                        );
                    }
                }
            }
            BoardOp::Unroute { net } => {
                if let Some(net) = net
                    && !self.tracks.iter().any(|track| &track.net == net)
                    && !self.vias.iter().any(|via| &via.net == net)
                {
                    return Err(format!(
                        "there are no tracks or vias of `{net}` to take away"
                    ));
                }
                let of = |known: &str| net.as_deref().is_none_or(|net| net == known);
                let (tracks, vias) = (
                    self.tracks.iter().filter(|track| of(&track.net)).count(),
                    self.vias.iter().filter(|via| of(&via.net)).count(),
                );
                self.tracks.retain(|track| !of(&track.net));
                self.vias.retain(|via| !of(&via.net));
                if tracks + vias > 0 {
                    changes.push(format!(
                        "{tracks} track{} and {vias} via{} of {} are gone",
                        if tracks == 1 { "" } else { "s" },
                        if vias == 1 { "" } else { "s" },
                        net.as_deref().unwrap_or("every net")
                    ));
                }
            }
            BoardOp::Via {
                net,
                at,
                drill,
                size,
            } => {
                if !nets(circuit).contains(net.as_str()) {
                    return Err(format!("the circuit has no net `{net}`"));
                }
                let usual = self.rules.set().via;
                let via = Via {
                    net: net.clone(),
                    at: *at,
                    drill: drill.unwrap_or(usual[0]),
                    size: size.unwrap_or(usual[1]),
                };
                let mut tried = Self::empty();
                tried.vias.push(via.clone());
                if let Some(problem) = tried.problems().into_iter().next() {
                    return Err(problem.message);
                }
                if !self.vias.contains(&via) {
                    changes.push(format!(
                        "a via of {net} at {}, {} with a hole of {}",
                        super::rules::place(via.at),
                        said(via.size),
                        said(via.drill)
                    ));
                    self.vias.push(via);
                }
            }
            BoardOp::Zone {
                net,
                layer,
                outline,
            } => {
                if !nets(circuit).contains(net.as_str()) {
                    return Err(format!("the circuit has no net `{net}`"));
                }
                let outline = match outline {
                    Some(outline) => outline.clone(),
                    None if self.outline.len() >= 3 => self.outline.clone(),
                    None => {
                        return Err(
                            "the board has no edge to pour up to: say the corners, or give it \
                             an outline first"
                                .to_owned(),
                        );
                    }
                };
                let zone = Zone {
                    net: net.clone(),
                    layer: layer.clone(),
                    outline,
                };
                let mut tried = Self::empty();
                tried.layers = self.layers;
                tried.zones.push(zone.clone());
                if let Some(problem) = tried.problems().into_iter().next() {
                    return Err(problem.message);
                }
                if let Some(other) = self
                    .zones
                    .iter()
                    .find(|known| known.layer == zone.layer && known.net != zone.net)
                    .filter(|known| known.outline == zone.outline)
                {
                    return Err(format!(
                        "the {layer} is poured with {} there already",
                        other.net
                    ));
                }
                if !self.zones.contains(&zone) {
                    self.zones
                        .retain(|known| !(known.net == zone.net && known.layer == zone.layer));
                    changes.push(format!(
                        "the {layer} is poured with {net}, inside {} corners",
                        zone.outline.len()
                    ));
                    self.zones.push(zone);
                }
            }
            BoardOp::Unzone { net, layer } => {
                let of = |zone: &Zone| {
                    &zone.net == net && layer.as_ref().is_none_or(|layer| &zone.layer == layer)
                };
                let count = self.zones.iter().filter(|zone| of(zone)).count();
                if count == 0 {
                    return Err(format!("there is no pour of `{net}` to take away"));
                }
                self.zones.retain(|zone| !of(zone));
                changes.push(format!(
                    "{count} pour{} of {net} {} gone",
                    if count == 1 { "" } else { "s" },
                    if count == 1 { "is" } else { "are" }
                ));
            }
            BoardOp::Width { net, class, width } => {
                let of = match (net, class) {
                    (Some(net), None) => {
                        if !nets(circuit).contains(net.as_str()) {
                            return Err(format!("the circuit has no net `{net}`"));
                        }
                        format!("net {net}")
                    }
                    (None, Some(class)) => {
                        if !["signal", "supply", "ground"].contains(&class.as_str()) {
                            return Err(format!(
                                "a class is signal, supply or ground, not `{class}`"
                            ));
                        }
                        format!("every {class} net")
                    }
                    _ => {
                        return Err(
                            "a width is for a net or for a class, one of the two".to_owned()
                        );
                    }
                };
                if let Some(width) = width
                    && !(50..=20_000).contains(width)
                {
                    return Err("a track is from 0.05 to 20 mm wide".to_owned());
                }
                let known = self
                    .rules
                    .widths
                    .iter()
                    .position(|known| &known.net == net && &known.class == class);
                match (width, known) {
                    (None, None) => {}
                    (None, Some(known)) => {
                        self.rules.widths.remove(known);
                        changes.push(format!("the tracks of {of} have their usual width again"));
                    }
                    (Some(width), known) => {
                        if known.is_none_or(|known| self.rules.widths[known].width != *width) {
                            changes.push(format!(
                                "the tracks of {of} are to be {} wide; the ones there are stay \
                                 as they are",
                                said(*width)
                            ));
                        }
                        let wanted = WidthOf {
                            net: net.clone(),
                            class: class.clone(),
                            width: *width,
                        };
                        match known {
                            Some(known) => self.rules.widths[known] = wanted,
                            None => self.rules.widths.push(wanted),
                        }
                    }
                }
            }
            BoardOp::Volts { net, volts, ac } => {
                if !nets(circuit).contains(net.as_str()) {
                    return Err(format!("the circuit has no net `{net}`"));
                }
                let known = self.rules.volts.iter().position(|known| &known.net == net);
                match (volts, known) {
                    (None, None) => {
                        return Err(format!("the board says nothing of what {net} is at"));
                    }
                    (None, Some(known)) => {
                        self.rules.volts.remove(known);
                        changes.push(format!("the board says nothing of what {net} is at again"));
                    }
                    (Some(volts), known) => {
                        let wanted = VoltsOf {
                            net: net.clone(),
                            volts: volts.trim().to_owned(),
                            ac: ac.unwrap_or(false),
                        };
                        let Some(figure) = wanted.figure() else {
                            return Err(format!(
                                "`{volts}` is not a voltage from -10 kV to 10 kV, written as \
                                 on a schematic: `450`, `6.3`, `-46V`"
                            ));
                        };
                        if wanted.ac && figure <= 0.0 {
                            return Err("an alternating voltage is said by its root mean square, \
                                 which is more than nothing"
                                .to_owned());
                        }
                        if circuit
                            .nets
                            .iter()
                            .any(|known| &known.name == net && known.class == "ground")
                        {
                            return Err(format!(
                                "{net} is the ground, which everything else is measured from"
                            ));
                        }
                        changes.push(if wanted.ac {
                            format!(
                                "{net} is taken to be at {} alternating, {} at its peak either \
                                 way: copper is spaced for that",
                                eng(figure, "V"),
                                eng(figure * std::f64::consts::SQRT_2, "V")
                            )
                        } else {
                            format!(
                                "{net} is taken to be at {}: copper is spaced for that",
                                eng(figure, "V")
                            )
                        });
                        match known {
                            Some(known) => self.rules.volts[known] = wanted,
                            None => self.rules.volts.push(wanted),
                        }
                    }
                }
            }
            BoardOp::Spacing { name, rows } => match (name, rows) {
                (None, None) => match self.rules.spacing.take() {
                    Some(table) => changes.push(format!(
                        "the table given as {} is held no more: spacing for voltage is by the \
                         tool's own figures",
                        table.name
                    )),
                    None => return Err("the board has no table of spacing".to_owned()),
                },
                (Some(name), Some(rows)) => {
                    let table = Spacing {
                        name: name.trim().to_owned(),
                        rows: rows.clone(),
                    };
                    if let Some(why) = table.wrong() {
                        return Err(why);
                    }
                    changes.push(format!(
                        "spacing for voltage is held to the table given as {} too, as it was \
                         given and where it asks more than the tool's own figures: {}",
                        table.name,
                        table
                            .rows
                            .iter()
                            .map(|row| format!("{} to {} V", said(row[1]), row[0]))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                    self.rules.spacing = Some(table);
                }
                _ => {
                    return Err(
                        "a table of spacing has a `name` and `rows`; with neither, the one \
                         there is is taken away"
                            .to_owned(),
                    );
                }
            },
            BoardOp::Rules { set, also } => {
                if set.is_none() && also.is_none() {
                    return Err("say the rule `set`, or the rules asked for `also`".to_owned());
                }
                if let Some(name) = set {
                    let known = rule_set_named(name).ok_or_else(|| {
                        format!("there is no rule set `{name}`: `daudio board rules` lists them")
                    })?;
                    let wanted = (known.name != "default").then(|| known.name.to_owned());
                    if self.rules.set != wanted {
                        self.rules.set = wanted;
                        changes.push(format!("the board is held to {}", known.line()));
                    }
                }
                if let Some(also) = also {
                    let mut wanted = Vec::new();
                    for rule in also {
                        if !OPTIONAL_RULES.contains(&rule.as_str()) {
                            return Err(format!(
                                "`{rule}` is not a rule that can be asked for: there are {}",
                                OPTIONAL_RULES.join(" and ")
                            ));
                        }
                        if !wanted.contains(rule) {
                            wanted.push(rule.clone());
                        }
                    }
                    wanted.sort();
                    if self.rules.also != wanted {
                        changes.push(if wanted.is_empty() {
                            "no optional rule is asked for".to_owned()
                        } else {
                            format!("also asked for: {}", wanted.join(", "))
                        });
                        self.rules.also = wanted;
                    }
                }
            }
            BoardOp::RouteAll {} => {
                if self.strips.is_some() {
                    return Err(
                        "a stripboard has no tracks to route: `strip_all` lays it out, and cuts \
                         and links connect it"
                            .to_owned(),
                    );
                }
                changes.extend(self.route_all(circuit, catalogue, rest)?);
            }
            BoardOp::Strips { across, down, run } => match (across, down) {
                (None, None) => {
                    if run.is_some() {
                        return Err("say how many holes across and down".to_owned());
                    }
                    if self.strips.take().is_some() {
                        changes.push(
                            "the board is a printed board again; its cuts and links are gone"
                                .to_owned(),
                        );
                    }
                }
                (Some(across), Some(down)) => {
                    if !self.tracks.is_empty() || !self.vias.is_empty() || !self.zones.is_empty() {
                        return Err(
                            "the board has tracks, vias or pours, which a stripboard has not: \
                             unroute it first"
                                .to_owned(),
                        );
                    }
                    let mut wanted = self
                        .strips
                        .clone()
                        .unwrap_or_else(|| super::Strips::new(*across, *down));
                    wanted.across = *across;
                    wanted.down = *down;
                    if let Some(run) = run {
                        wanted.run.clone_from(run);
                    }
                    let mut tried = Self::empty();
                    tried.outline = wanted.outline();
                    tried.strips = Some(wanted.clone());
                    if let Some(problem) = tried.problems().into_iter().next() {
                        return Err(problem.message);
                    }
                    if self.strips.as_ref() != Some(&wanted) {
                        changes.push(format!(
                            "the board is a stripboard of {across} holes across and {down} down, \
                             its strips running {}",
                            wanted.run
                        ));
                        self.outline = wanted.outline();
                        self.strips = Some(wanted);
                        self.enclosure = None;
                    }
                }
                _ => return Err("a stripboard's size is holes across and down, both".to_owned()),
            },
            BoardOp::Cut { at, mend } => {
                let Some(strips) = &mut self.strips else {
                    return Err(
                        "only a stripboard has strips to cut: `strips` makes it one".to_owned()
                    );
                };
                let said = super::hole_said(*at);
                if !(1..=strips.across).contains(&at[0]) || !(1..=strips.down).contains(&at[1]) {
                    return Err(format!(
                        "the board has no hole {said}: it is {} across and {} down",
                        strips.across, strips.down
                    ));
                }
                let known = strips.cuts.iter().position(|cut| cut == at);
                match (mend.unwrap_or(false), known) {
                    (false, None) => {
                        strips.cuts.push(*at);
                        changes.push(format!("the strip is cut at hole {said}"));
                    }
                    (true, Some(known)) => {
                        strips.cuts.remove(known);
                        changes.push(format!("the strip is whole again at hole {said}"));
                    }
                    (true, None) => return Err(format!("there is no cut at hole {said}")),
                    (false, Some(_)) => {}
                }
            }
            BoardOp::Link { from, to, remove } => {
                let Some(strips) = &mut self.strips else {
                    return Err("only a stripboard has links: `strips` makes it one".to_owned());
                };
                for end in [from, to] {
                    if !(1..=strips.across).contains(&end[0])
                        || !(1..=strips.down).contains(&end[1])
                    {
                        return Err(format!(
                            "the board has no hole {}: it is {} across and {} down",
                            super::hole_said(*end),
                            strips.across,
                            strips.down
                        ));
                    }
                }
                if from == to {
                    return Err("a link goes from one hole to another".to_owned());
                }
                let said = format!("{} to {}", super::hole_said(*from), super::hole_said(*to));
                let known = strips
                    .links
                    .iter()
                    .position(|link| *link == [*from, *to] || *link == [*to, *from]);
                match (remove.unwrap_or(false), known) {
                    (false, None) => {
                        strips.links.push([*from.min(to), *from.max(to)]);
                        changes.push(format!("a link from hole {said}"));
                    }
                    (true, Some(known)) => {
                        strips.links.remove(known);
                        changes.push(format!("the link from hole {said} is gone"));
                    }
                    (true, None) => return Err(format!("there is no link from hole {said}")),
                    (false, Some(_)) => {}
                }
            }
            BoardOp::StripAll {} => {
                changes.extend(self.strip_all(circuit, catalogue)?);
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
        self.changed_by_at(ops, circuit, catalogue, None)
    }

    /// The board after `ops`, where the circuit's run at rest is known:
    /// what is chosen for a part with no rating on record (`fill`) and
    /// what the router keeps (`route_all`, `route` from pad to pad)
    /// then follow what the run found, as the check holds them to it.
    /// The run is given: nothing is run here.
    pub fn changed_by_at(
        &self,
        ops: &[BoardOp],
        circuit: &Circuit,
        catalogue: &[Part],
        rest: Option<&OperatingPoint>,
    ) -> Result<(Self, Vec<String>), OpError> {
        let mut board = self.clone();
        let mut changes = Vec::new();
        for (index, op) in ops.iter().enumerate() {
            board
                .apply(op, circuit, catalogue, rest, &mut changes)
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
        Self::started_at(circuit, catalogue, None)
    }

    /// A new board for a circuit whose run at rest is known: a part
    /// with no rating on record is sized by what the run found.
    pub fn started_at(
        circuit: &Circuit,
        catalogue: &[Part],
        rest: Option<&OperatingPoint>,
    ) -> Result<(Self, Vec<String>), OpError> {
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
        Self::empty().changed_by_at(&ops, circuit, catalogue, rest)
    }

    /// Whether any of these operations takes the circuit's run at rest
    /// where there is one: what sizes a part or looks for a track's way.
    pub fn takes_the_run(ops: &[BoardOp]) -> bool {
        ops.iter().any(|op| {
            matches!(
                op,
                BoardOp::Fill {}
                    | BoardOp::RouteAll {}
                    | BoardOp::Route {
                        from: Some(_),
                        to: Some(_),
                        ..
                    }
            )
        })
    }
}
