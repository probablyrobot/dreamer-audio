//! A board: where the parts of a circuit are, and the copper between them.
//!
//! `board.json` holds only what the circuit does not: the outline, each
//! part's footprint, place, side and turn, the tracks, vias, zones, holes
//! and text (`docs/board-file.md`). Which parts there are and what is
//! connected to what come from the circuit, every time: [`Board::left`]
//! says where the two disagree, as work still to do, and nothing here
//! ever changes a circuit.
//!
//! Lengths are whole micrometres, X to the right and Y downwards, seen
//! from the front of the board.

pub mod boxes;
mod check;
mod enclosure;
mod fab;
mod footprint;
mod kicad;
mod left;
mod op;
mod place;
mod pour;
pub use pour::Poured;
mod print;
mod room;
mod route;
mod rules;
pub mod scene;
mod strips;
mod summary;
mod template;
mod write;

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

pub use crate::circuit::Problem;
pub use enclosure::{Enclosure, controls_across, enclosure_named, enclosures, lamps_across};
pub use fab::{Drilled, EDGE_LINE, FabFile, MASK_BACK, PRINT_LINE, PRINT_TALL};
pub use footprint::{
    By, Footprint, Held, OVER_LEAD, PAD_SHAPES, Pad, PinPads, Section, Seen, USUAL_CAN_VOLTS,
    USUAL_FILM_VOLTS, USUAL_WATTS, Wanted, body_of, can_across, chosen, mm, name_problem,
    of_package, on_wires, pads_of, said, sheet_of, shipped, shipped_named, smaller_than_body,
    unverified, usual,
};
pub use kicad::from_kicad;
pub use left::{Airwire, Device, Left, OffWire, PadAt, devices};
pub use op::{BoardOp, OP_NAMES, OpError, What};
pub use print::{PRINT_CLEAR, Print, Printed};
pub use room::Room;
pub use rules::{
    Asked, Copper, Fault, Figure, Kind, OPTIONAL_RULES, RuleSet, Rules, SEPARATION, Spacing, Span,
    VoltsOf, WidthOf, faults_text, rule_set_named, rule_sets, spacing_for_voltage,
    width_for_current,
};
pub use strips::{Hole as StripHole, PITCH, Strips, hole_said};
pub use summary::left_text;
pub use template::{Drilling, PanelHole, RULER, SHEET};

/// The name of a project's board file.
pub const FILE: &str = "board.json";

pub const FORMAT: u32 = 1;

/// A place on the board, in micrometres.
pub type Point = [i32; 2];

/// The sides a part can be on, and the outer copper layers.
pub const SIDES: [&str; 2] = ["front", "back"];

/// How many copper layers a board may have.
pub const LAYER_COUNTS: [u8; 3] = [2, 4, 6];

/// The names of a board's copper layers, from the front to the back:
/// `front`, `inner1`, `inner2`, `back`.
pub fn layer_names(layers: u8) -> Vec<String> {
    let mut names = vec!["front".to_owned()];
    names.extend((1..layers.saturating_sub(1)).map(|inner| format!("inner{inner}")));
    names.push("back".to_owned());
    names
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub format: u32,
    /// How many copper layers it has.
    #[serde(default = "two")]
    pub layers: u8,
    /// Its edge, as the corners of one closed shape; empty while it has
    /// none.
    #[serde(default)]
    pub outline: Vec<Point>,
    /// The enclosure it is made for, by its template's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enclosure: Option<String>,
    /// Areas nothing is to be placed in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keepouts: Vec<Keepout>,
    /// On a stripboard: its holes, its cuts and its links. A board with
    /// strips has no tracks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strips: Option<Strips>,
    /// What of the circuit is not on the board: on the chassis or a
    /// panel, and wired to the board's pads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<Off>,
    /// The rules it is held to, where they are not the usual.
    #[serde(default, skip_serializing_if = "Rules::is_usual")]
    pub rules: Rules,
    /// Footprints of its own, beside the ones that come with the app.
    #[serde(default)]
    pub footprints: Vec<Footprint>,
    /// What is on it: the circuit's parts, its ports, and pads for wires.
    #[serde(default)]
    pub parts: Vec<Placed>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub vias: Vec<Via>,
    #[serde(default)]
    pub zones: Vec<Zone>,
    #[serde(default)]
    pub holes: Vec<Hole>,
    #[serde(default)]
    pub texts: Vec<Text>,
}

fn two() -> u8 {
    2
}

/// An area of the board that is kept free: under a heatsink, about a
/// tube, where a transformer stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keepout {
    pub name: String,
    /// Left, top, right, bottom.
    pub area: [i32; 4],
    /// What it is kept free for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// Whether a pour is held back from it too. A keep-out is for
    /// placing and for tracks, and copper may be poured under what
    /// stands in it; one that is kept for voltage or for hardware that
    /// touches the board says this, and no pour comes into it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_pour: bool,
}

/// Something of the circuit that is not on the board. It is exactly one
/// of: a part (`ref`, the device's reference) or a port (`port`) that is
/// on the chassis or a panel, each pin wired to a pad of the board on
/// its net; or a net (`net`) that is joined by wire and gets no copper.
/// It has no footprint and no place, and nothing is left to do for it
/// but a pad for each wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Off {
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<String>,
    /// Where it is, in a few words: `the chassis`, `the front panel`.
    #[serde(rename = "where", default, skip_serializing_if = "String::is_empty")]
    pub place: String,
    /// The pad a pin's wire goes to, where that is said: `V1a.p` to
    /// `v1-plate`, a port's own name to its pad. A port's pad is
    /// `port:NAME`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub to: BTreeMap<String, String>,
}

/// What is off the board, by which it is named in a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OffKey<'a> {
    Part(&'a str),
    Port(&'a str),
    Net(&'a str),
}

impl fmt::Display for OffKey<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Part(reference) => write!(f, "{reference}"),
            Self::Port(name) => write!(f, "port {name}"),
            Self::Net(name) => write!(f, "net {name}"),
        }
    }
}

impl Off {
    /// What it is; none if the file says none or more than one.
    pub fn key(&self) -> Option<OffKey<'_>> {
        match (&self.reference, &self.port, &self.net) {
            (Some(reference), None, None) => Some(OffKey::Part(reference)),
            (None, Some(port), None) => Some(OffKey::Port(port)),
            (None, None, Some(net)) => Some(OffKey::Net(net)),
            _ => None,
        }
    }

    /// Where it is, as the end of a sentence: `on the chassis`, or with
    /// nothing said only that it is off the board.
    pub fn place_said(&self) -> String {
        if self.place.is_empty() {
            "off the board".to_owned()
        } else {
            format!("off the board, on {}", self.place)
        }
    }
}

/// One thing on the board with a footprint. It is exactly one of: a part
/// of the circuit (`ref`, the device's reference: `U1` for `U1a` and
/// `U1b`), one of the circuit's ports (`port`), or a pad for a wire on a
/// net (`pad` and `net`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placed {
    #[serde(rename = "ref", default)]
    pub reference: Option<String>,
    #[serde(default)]
    pub port: Option<String>,
    #[serde(default)]
    pub pad: Option<String>,
    /// The net a wire's pad is on.
    #[serde(default)]
    pub net: Option<String>,
    pub footprint: String,
    /// Where its footprint's middle is; none until it is placed.
    #[serde(default)]
    pub at: Option<Point>,
    /// `front` or `back`.
    #[serde(default = "front")]
    pub side: String,
    /// Turned by so many degrees, counter-clockwise seen from its side.
    #[serde(default)]
    pub rot: u16,
    /// Not to be moved by a step that places everything.
    #[serde(default)]
    pub locked: bool,
    /// The net the part's own metal is on, where it is not the
    /// chassis's: its body, the screws in its mounting holes, its lugs.
    #[serde(default)]
    pub metal: Option<String>,
}

fn front() -> String {
    "front".to_owned()
}

/// What a thing on the board is, by which it is named in a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key<'a> {
    Part(&'a str),
    Port(&'a str),
    Pad(&'a str),
}

impl fmt::Display for Key<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Part(reference) => write!(f, "{reference}"),
            Self::Port(name) => write!(f, "port {name}"),
            Self::Pad(name) => write!(f, "pad {name}"),
        }
    }
}

impl Placed {
    /// What it is; none if the file says none or more than one.
    pub fn key(&self) -> Option<Key<'_>> {
        match (&self.reference, &self.port, &self.pad) {
            (Some(reference), None, None) => Some(Key::Part(reference)),
            (None, Some(port), None) => Some(Key::Port(port)),
            (None, None, Some(pad)) => Some(Key::Pad(pad)),
            _ => None,
        }
    }

    /// Where a point of its footprint is on the board: mirrored if it is
    /// on the back, turned, then moved. None while it has no place.
    pub fn point(&self, local: Point) -> Option<Point> {
        let at = self.at?;
        let back = self.side == "back";
        let x = if back { -local[0] } else { local[0] };
        let y = local[1];
        // Counter-clockwise on a screen whose Y grows downwards; seen
        // from the back that is the other way.
        let (sin, cos) = match self.rot % 360 {
            0 => (0.0, 1.0),
            90 => (1.0, 0.0),
            180 => (0.0, -1.0),
            270 => (-1.0, 0.0),
            other => f64::from(other).to_radians().sin_cos(),
        };
        let sin = if back { -sin } else { sin };
        let (x, y) = (f64::from(x), f64::from(y));
        Some([
            at[0] + (x * cos + y * sin).round() as i32,
            at[1] + (-x * sin + y * cos).round() as i32,
        ])
    }
}

/// A run of copper on one layer, from point to point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub net: String,
    pub layer: String,
    pub width: i32,
    pub points: Vec<Point>,
}

/// A plated hole that joins every layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Via {
    pub net: String,
    pub at: Point,
    /// The hole's diameter.
    pub drill: i32,
    /// The copper's diameter.
    pub size: i32,
}

/// An area of one layer filled with copper of one net.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub net: String,
    pub layer: String,
    pub outline: Vec<Point>,
}

/// A hole that is no pad's and no via's: for a screw or a standoff. It
/// has no copper of its own and is on no net.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hole {
    pub at: Point,
    pub drill: i32,
    /// Whether its wall is plated; a maker drills the two kinds apart.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plated: bool,
    /// How far about its edge no copper is to come: the room a screw's
    /// head, a washer or a standoff takes. Nothing where the rule
    /// set's clearance is enough.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub clear: i32,
}

fn is_zero(value: &i32) -> bool {
    *value == 0
}

impl Hole {
    /// How far from its edge copper is to stay, under a rule set that
    /// asks `clearance` of any hole: the more of the two.
    pub fn keeps(&self, clearance: i32) -> i32 {
        self.clear.max(clearance)
    }
}

/// Words printed on a side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Text {
    pub text: String,
    pub at: Point,
    #[serde(default = "front")]
    pub side: String,
    /// The height of a capital.
    pub size: i32,
    #[serde(default)]
    pub rot: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    Shape(String),
    Newer(u32),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape(message) => write!(f, "{message}"),
            Self::Newer(format) => write!(
                f,
                "the board is in format {format}, from a newer dreamer-audio; this one reads \
                 format {FORMAT}"
            ),
        }
    }
}

impl std::error::Error for ReadError {}

impl Board {
    /// A board with nothing on it and no edge.
    pub fn empty() -> Self {
        Self {
            format: FORMAT,
            layers: 2,
            outline: Vec::new(),
            enclosure: None,
            keepouts: Vec::new(),
            off: Vec::new(),
            rules: Rules::default(),
            strips: None,
            footprints: Vec::new(),
            parts: Vec::new(),
            tracks: Vec::new(),
            vias: Vec::new(),
            zones: Vec::new(),
            holes: Vec::new(),
            texts: Vec::new(),
        }
    }

    pub fn from_json(text: &str) -> Result<Self, ReadError> {
        #[derive(Deserialize)]
        struct Header {
            format: Option<u32>,
        }
        let header: Header =
            serde_json::from_str(text).map_err(|error| ReadError::Shape(error.to_string()))?;
        match header.format {
            None => {
                return Err(ReadError::Shape(
                    "missing field `format`; a board file starts with \"format\": 1".to_owned(),
                ));
            }
            Some(0) => return Err(ReadError::Shape("format 0 is not a format".to_owned())),
            Some(format) if format > FORMAT => return Err(ReadError::Newer(format)),
            Some(_) => {}
        }
        serde_json::from_str(text).map_err(|error| ReadError::Shape(error.to_string()))
    }

    /// The footprint called `name`: one of the board's own, or one that
    /// comes with the app.
    pub fn footprint(&self, name: &str) -> Option<&Footprint> {
        self.footprints
            .iter()
            .find(|footprint| footprint.name == name)
            .or_else(|| shipped_named(name).filter(|footprint| footprint.name == name))
    }

    /// What of the board is held to no maker's sheet: each footprint
    /// that comes with the app and has none yet, with what stands on
    /// it. Such a footprint is ours, as its package commonly is, and
    /// not verified: the part in hand is to be held against it before
    /// the board is ordered.
    pub fn unverified(&self) -> Vec<String> {
        let mut found: Vec<(&str, Vec<String>)> = Vec::new();
        for placed in &self.parts {
            let name = placed.footprint.as_str();
            // One of the board's own of that name is its own business.
            if self.footprints.iter().any(|own| own.name == name)
                || footprint::unverified(name).is_none()
            {
                continue;
            }
            let what = placed.key().map(|key| key.to_string()).unwrap_or_default();
            match found.iter_mut().find(|(known, _)| *known == name) {
                Some((_, on)) => on.push(what),
                None => found.push((name, vec![what])),
            }
        }
        found
            .into_iter()
            .map(|(name, on)| {
                format!(
                    "{name} ({}) is ours and not verified, {}: hold the part against `daudio \
                     board footprints {name}` before the board is ordered",
                    on.join(", "),
                    footprint::unverified(name).unwrap_or_default()
                )
            })
            .collect()
    }

    /// The thing on the board that is `key`.
    pub fn placed(&self, key: Key<'_>) -> Option<&Placed> {
        self.parts.iter().find(|placed| placed.key() == Some(key))
    }

    /// Whether something of the circuit is said to be off the board.
    pub fn is_off(&self, key: OffKey<'_>) -> bool {
        self.off.iter().any(|off| off.key() == Some(key))
    }

    /// The names of its copper layers, front to back.
    pub fn layer_names(&self) -> Vec<String> {
        layer_names(self.layers)
    }

    /// The rectangle its outline fits in: left, top, right, bottom.
    pub fn extent(&self) -> Option<[i32; 4]> {
        let xs = || self.outline.iter().map(|point| point[0]);
        let ys = || self.outline.iter().map(|point| point[1]);
        Some([xs().min()?, ys().min()?, xs().max()?, ys().max()?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(side: &str, rot: u16) -> Placed {
        Placed {
            reference: Some("R1".to_owned()),
            port: None,
            pad: None,
            net: None,
            footprint: "AXIAL-10.16".to_owned(),
            at: Some([10_000, 20_000]),
            side: side.to_owned(),
            rot,
            locked: false,
            metal: None,
        }
    }

    #[test]
    fn a_point_of_a_footprint_is_turned_and_mirrored_onto_the_board() {
        // A pad 5 mm to the right of the middle.
        let pad = [5_000, 0];
        assert_eq!(placed("front", 0).point(pad), Some([15_000, 20_000]));
        // Turned a quarter counter-clockwise it is above, where Y is less.
        assert_eq!(placed("front", 90).point(pad), Some([10_000, 15_000]));
        assert_eq!(placed("front", 180).point(pad), Some([5_000, 20_000]));
        assert_eq!(placed("front", 270).point(pad), Some([10_000, 25_000]));
        // On the back, seen from the front, it is to the left; and a turn
        // that is counter-clockwise from its own side is clockwise here.
        assert_eq!(placed("back", 0).point(pad), Some([5_000, 20_000]));
        assert_eq!(placed("back", 90).point(pad), Some([10_000, 15_000]));
        assert_eq!(placed("back", 0).point([0, 3_000]), Some([10_000, 23_000]));
        // An eighth of a turn: 5 mm at 45 degrees.
        assert_eq!(placed("front", 45).point(pad), Some([13_536, 16_464]));
        let mut nowhere = placed("front", 0);
        nowhere.at = None;
        assert_eq!(nowhere.point(pad), None);
    }

    #[test]
    fn layers_are_named_from_the_front_to_the_back() {
        assert_eq!(layer_names(2), ["front", "back"]);
        assert_eq!(layer_names(4), ["front", "inner1", "inner2", "back"]);
        assert_eq!(Board::empty().layer_names(), ["front", "back"]);
    }

    #[test]
    fn a_board_from_a_newer_version_is_said_to_be() {
        assert_eq!(
            Board::from_json(r#"{"format": 2}"#)
                .unwrap_err()
                .to_string(),
            "the board is in format 2, from a newer dreamer-audio; this one reads format 1"
        );
        assert!(
            Board::from_json("{}")
                .unwrap_err()
                .to_string()
                .contains("missing field `format`")
        );
        assert!(
            Board::from_json(r#"{"format": 1, "copper": []}"#)
                .unwrap_err()
                .to_string()
                .contains("unknown field `copper`")
        );
        assert_eq!(
            Board::from_json(r#"{"format": 1}"#).unwrap(),
            Board::empty()
        );
    }
}
