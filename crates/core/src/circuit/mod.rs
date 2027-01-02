//! The circuit file, `circuit.json`: the whole truth about a circuit,
//! enough to draw it, simulate it and price it.
//!
//! Reading is strict: an unknown field is an error, so a misspelt one is
//! not silently dropped. Writing is canonical: the same circuit always
//! gives the same bytes, with one component, net, control, port or probe
//! per line, so a change to one is a change to one line.

mod kind;
mod op;
mod sheet;
mod summary;
mod validate;
mod value;
mod write;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

pub use kind::{ControlKind, KINDS, Kind, ValueRule, closest_kind, kind_named, kinds};
pub use op::{CircuitOp, Field, OP_NAMES, OpError};
pub use sheet::{ARRANGEMENTS, Arrangement, Drawn, Placed, Places, Put};
pub(crate) use validate::is_name;
pub use validate::{FARTHEST, Problem};
pub use value::{
    Pot, Taper, Transformer, Unit, parse_pot, parse_pot_made, parse_quantity, parse_ratio,
    parse_transformer,
};

/// The format this build reads and writes.
pub const FORMAT: u32 = 1;

/// What a net is for. Exactly one net is the ground: every voltage is
/// measured from it.
pub const NET_CLASSES: [&str; 3] = ["signal", "supply", "ground"];

/// What a port is: where the signal comes in, where it leaves, or a supply.
pub const PORT_KINDS: [&str; 3] = ["input", "output", "supply"];

/// What drives an input: a guitar pickup, a line output, or an ideal source.
pub const SOURCE_KINDS: [&str; 3] = ["pickup", "line", "ideal"];

/// What an output drives: a resistance (with any capacitance beside it),
/// or a loudspeaker.
pub const LOAD_KINDS: [&str; 2] = ["resistive", "speaker"];

/// A point on the drawing grid.
pub type Point = [i32; 2];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Circuit {
    pub format: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Where the circuit came from, if it is somebody else's.
    #[serde(default)]
    pub origin: Option<Origin>,
    /// The stages, from the input on the left to the output on the right.
    #[serde(default)]
    pub stages: Vec<Stage>,
    #[serde(default)]
    pub components: Vec<Component>,
    #[serde(default)]
    pub nets: Vec<Net>,
    #[serde(default)]
    pub controls: Vec<Control>,
    #[serde(default)]
    pub ports: Vec<Port>,
    #[serde(default)]
    pub probes: Vec<Probe>,
    /// The places of the single-sheet arrangement, once there are any:
    /// see [`Arrangement`]. The places in the lines above are the
    /// staged one's.
    #[serde(default)]
    pub single: Option<Places>,
}

/// How a circuit that is somebody else's got here: read from a `file`
/// the source gives, or `transcribed` by reading its drawing.
pub const ORIGINS: [&str; 2] = ["file", "transcribed"];

/// Where a circuit came from, and whether it is known to be the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    /// The address it was read at, or its title and author.
    pub source: String,
    /// One of [`ORIGINS`].
    pub how: String,
    /// What was held against the source and agreed, once something was. A
    /// transcription with nothing here is unverified: it may not be the
    /// circuit its source shows.
    #[serde(default)]
    pub checked: String,
}

impl Origin {
    /// The origin in a line, with whether it can be relied on.
    pub fn said(&self) -> String {
        let how = if self.how == "transcribed" {
            "transcribed from"
        } else {
            "read from a file of"
        };
        match (self.unverified(), self.checked.is_empty()) {
            (true, _) => format!(
                "unverified: {how} {}, and not yet checked against it",
                self.source
            ),
            (false, true) => format!("{how} {}", self.source),
            (false, false) => format!("{how} {}; checked: {}", self.source, self.checked),
        }
    }

    /// Whether this is a transcription nobody has checked yet.
    pub fn unverified(&self) -> bool {
        self.how == "transcribed" && self.checked.is_empty()
    }
}

/// A named group of components: "input buffer", "tone stack".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    /// `R1`, `Q2`, or a section of a device: `V1a`, `U1b`, `SW1c`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// One of [`KINDS`], by name.
    pub kind: String,
    /// `4.7k`, `22n`, `500k log`; kinds simulated from a model have none.
    #[serde(default)]
    pub value: Option<String>,
    /// The device model it is simulated with.
    #[serde(default)]
    pub model: Option<String>,
    /// The part to buy, when that is decided: `2N5088`, `WIMA MKS2`.
    #[serde(default)]
    pub part: Option<String>,
    /// The net on each pin. `null` is a pin left unconnected on purpose; a
    /// pin that is not listed is a mistake.
    pub pins: BTreeMap<String, Option<String>>,
    #[serde(default)]
    pub stage: Option<String>,
    /// Where it is drawn. A component not yet placed has none.
    #[serde(default)]
    pub at: Option<Point>,
    /// Degrees, counter-clockwise: 0, 90, 180 or 270.
    #[serde(default)]
    pub rot: u16,
    #[serde(default)]
    pub mirror: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Net {
    pub name: String,
    /// One of [`NET_CLASSES`]. A net that is used but not listed is a
    /// signal net.
    #[serde(default = "signal")]
    pub class: String,
    /// The drawn wires, each `[x1, y1, x2, y2]`.
    #[serde(default)]
    pub wires: Vec<[i32; 4]>,
    /// Where the net is shown by its symbol instead of a wire: a ground
    /// symbol, a supply rail, or its name.
    #[serde(default)]
    pub flags: Vec<Flag>,
}

fn signal() -> String {
    "signal".to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flag {
    pub at: Point,
    #[serde(default)]
    pub rot: u16,
}

/// The setting of a potentiometer, trimmer or switch. It belongs to the
/// whole device: `RV1` sets both `RV1a` and `RV1b`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    /// The device, without a section letter.
    #[serde(rename = "ref")]
    pub reference: String,
    /// What is printed beside the knob: "Drive".
    pub name: String,
    pub setting: Setting,
}

/// A rotation from 0 (fully counter-clockwise) to 1, or a switch position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Setting {
    Rotation(f64),
    Position(String),
}

impl fmt::Display for Setting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rotation(turn) => write!(f, "{turn}"),
            Self::Position(position) => write!(f, "\"{position}\""),
        }
    }
}

/// Where the circuit meets the world. Everything is measured from the
/// ground net.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    pub name: String,
    /// One of [`PORT_KINDS`].
    pub kind: String,
    pub net: String,
    /// An input's source.
    #[serde(default)]
    pub source: Option<Termination>,
    /// An output's load.
    #[serde(default)]
    pub load: Option<Termination>,
    /// A supply's voltage, `9` or `-15`.
    #[serde(default)]
    pub voltage: Option<String>,
    /// A supply's internal resistance, when it matters.
    #[serde(default)]
    pub resistance: Option<String>,
    /// An input's: the largest its source gives, as a peak voltage
    /// (`100m`, `2`). What is done with it is whoever reads it's: a
    /// live model is held to ngspice at it and below it.
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub at: Option<Point>,
    #[serde(default)]
    pub rot: u16,
}

/// What is on the other side of an input or output: its kind and the
/// impedance it presents. A pickup is a resistance and inductance in
/// series with its cable's capacitance across; a speaker's resistance is
/// its nominal impedance, and it may say its voice coil's inductance,
/// the frequency its cone resonates at and how sharply (`q`): what it
/// does not say is the usual of a guitar loudspeaker, in the netlist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Termination {
    pub kind: String,
    #[serde(default)]
    pub resistance: Option<String>,
    #[serde(default)]
    pub inductance: Option<String>,
    #[serde(default)]
    pub capacitance: Option<String>,
    /// A speaker's: where its cone resonates, `45Hz`.
    #[serde(default)]
    pub resonance: Option<String>,
    /// A speaker's: the resonance's Q as the amplifier sees it, a plain
    /// number.
    #[serde(default)]
    pub q: Option<String>,
    /// A speaker's: the id of its record in the catalogue, whose
    /// figures are simulated where the load does not say its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
}

/// A named point to measure: the voltage of a net (against `minus`, or
/// the ground), or the current through a two-pin component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub name: String,
    #[serde(default)]
    pub net: Option<String>,
    #[serde(default)]
    pub minus: Option<String>,
    #[serde(default)]
    pub through: Option<String>,
    #[serde(default)]
    pub at: Option<Point>,
}

/// Why a file could not be read as a circuit at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// Not JSON, or not shaped like a circuit; with the line and column.
    Shape(String),
    /// Written by a newer version of the app.
    Newer(u32),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape(message) => write!(f, "{message}"),
            Self::Newer(format) => write!(
                f,
                "the circuit is in format {format}, from a newer dreamer-audio; this one \
                 reads format {FORMAT}"
            ),
        }
    }
}

impl std::error::Error for ReadError {}

impl Circuit {
    /// The largest the source of an input gives, as a peak voltage,
    /// where the input states it (`level`), with the input's name: the
    /// input named, or the first that has a source. Nothing where that
    /// input states none.
    pub fn stated_level(&self, input: Option<&str>) -> Option<(f64, &str)> {
        let mut inputs = self
            .ports
            .iter()
            .filter(|port| port.kind == "input" && port.source.is_some());
        let port = match input {
            Some(name) => inputs.find(|port| port.name == name),
            None => inputs.next(),
        }?;
        port.level
            .as_deref()
            .and_then(|text| parse_quantity(text, Unit::Volt))
            .filter(|volts| *volts > 0.0 && volts.is_finite())
            .map(|volts| (volts, port.name.as_str()))
    }

    /// The supply nets that are under the ground, for a drawing, which
    /// has such a rail at the bottom where the supplies over the ground
    /// are at the top. One is a net a supply port holds at a negative
    /// voltage; and a supply net with no port takes after the port's
    /// net it is joined to through the least resistance, by resistors
    /// and inductors and other supply nets: the negative rail behind a
    /// fuse's resistance, a bias fed from a negative supply. One that is
    /// joined to none is taken to be over the ground.
    pub fn supplies_under(&self) -> BTreeSet<String> {
        let supply = |net: &str| {
            self.nets
                .iter()
                .any(|known| known.name == net && known.class == "supply")
        };
        // Each port's net with whether it is under, at no distance.
        let mut nearest: BTreeMap<String, (f64, bool)> = BTreeMap::new();
        for port in self.ports.iter().filter(|port| port.kind == "supply") {
            let under = port
                .voltage
                .as_deref()
                .and_then(|volts| parse_quantity(volts, Unit::Volt))
                .is_some_and(|volts| volts < 0.0);
            let known = nearest.entry(port.net.clone()).or_insert((0.0, under));
            known.1 |= under;
        }
        // What joins two supply nets, and by how many ohms.
        let mut joins: Vec<(&str, &str, f64)> = Vec::new();
        for component in &self.components {
            let ohms = match component.kind.as_str() {
                "resistor" => component
                    .value
                    .as_deref()
                    .and_then(|value| parse_quantity(value, Unit::Ohm)),
                "inductor" => Some(0.0),
                _ => None,
            };
            let mut ends = component.pins.values().flatten();
            if let (Some(ohms), Some(a), Some(b), None) =
                (ohms, ends.next(), ends.next(), ends.next())
                && supply(a)
                && supply(b)
            {
                joins.push((a, b, ohms));
            }
        }
        // Nearer first, until nothing comes nearer: there are few rails.
        loop {
            let mut nearer = false;
            for (a, b, ohms) in &joins {
                for (from, to) in [(a, b), (b, a)] {
                    let Some((far, under)) = nearest.get(*from).copied() else {
                        continue;
                    };
                    let reached = far + ohms;
                    if nearest.get(*to).is_none_or(|known| reached < known.0) {
                        nearest.insert((*to).to_owned(), (reached, under));
                        nearer = true;
                    }
                }
            }
            if !nearer {
                break;
            }
        }
        nearest
            .into_iter()
            .filter(|(_, (_, under))| *under)
            .map(|(net, _)| net)
            .collect()
    }

    /// A circuit with nothing in it but a ground to start from.
    pub fn empty(name: &str) -> Self {
        Self {
            format: FORMAT,
            name: name.to_owned(),
            description: String::new(),
            origin: None,
            stages: Vec::new(),
            components: Vec::new(),
            nets: vec![Net {
                name: "gnd".to_owned(),
                class: "ground".to_owned(),
                wires: Vec::new(),
                flags: Vec::new(),
            }],
            controls: Vec::new(),
            ports: Vec::new(),
            probes: Vec::new(),
            single: None,
        }
    }

    /// Reads a circuit file. This checks its shape only; [`Self::problems`]
    /// says whether it makes sense as a circuit.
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
                    "missing field `format`; a circuit file starts with \"format\": 1".to_owned(),
                ));
            }
            Some(0) => return Err(ReadError::Shape("format 0 is not a format".to_owned())),
            Some(format) if format > FORMAT => return Err(ReadError::Newer(format)),
            Some(_) => {}
        }
        serde_json::from_str(text).map_err(|error| ReadError::Shape(error.to_string()))
    }
}

/// A reference split into its device and its section: `V1a` is device `V1`,
/// section `a`. `None` if it is not a reference.
pub fn split_reference(reference: &str) -> Option<(&str, Option<char>)> {
    let letters = reference.bytes().take_while(u8::is_ascii_uppercase).count();
    let digits = reference[letters..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    if letters == 0 || digits == 0 {
        return None;
    }
    let device = &reference[..letters + digits];
    match &reference[letters + digits..] {
        "" => Some((device, None)),
        section if section.len() == 1 && section.as_bytes()[0].is_ascii_lowercase() => {
            Some((device, section.chars().next()))
        }
        _ => None,
    }
}

/// Orders names as a person would: `R2` before `R10`, `C1` before `R1`.
pub fn natural_order(a: &str, b: &str) -> std::cmp::Ordering {
    fn pieces(text: &str) -> Vec<(String, u64)> {
        let mut pieces = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            let letters = rest
                .find(|c: char| c.is_ascii_digit())
                .unwrap_or(rest.len());
            let digits = rest[letters..]
                .find(|c: char| !c.is_ascii_digit())
                .map_or(rest.len(), |at| letters + at);
            let number = rest[letters..digits].parse().unwrap_or(u64::MAX);
            pieces.push((rest[..letters].to_owned(), number));
            rest = &rest[digits..];
        }
        pieces
    }
    pieces(a).cmp(&pieces(b)).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_split_into_device_and_section() {
        assert_eq!(split_reference("R1"), Some(("R1", None)));
        assert_eq!(split_reference("V1a"), Some(("V1", Some('a'))));
        assert_eq!(split_reference("SW12c"), Some(("SW12", Some('c'))));
        for bad in ["r1", "R", "1", "R1A", "R1ab", "R-1", "R 1", ""] {
            assert_eq!(split_reference(bad), None, "{bad}");
        }
    }

    #[test]
    fn names_sort_as_a_person_would_sort_them() {
        let mut names = vec!["R10", "R2", "C1", "R1", "V1b", "V1a", "RV1", "Q2"];
        names.sort_by(|a, b| natural_order(a, b));
        assert_eq!(names, ["C1", "Q2", "R1", "R2", "R10", "RV1", "V1a", "V1b"]);
    }

    #[test]
    fn a_file_that_is_not_a_circuit_says_where() {
        let error = Circuit::from_json("{\"format\": 1, \"componets\": []}").unwrap_err();
        assert!(
            error.to_string().contains("unknown field `componets`"),
            "{error}"
        );
        let error = Circuit::from_json("{\"components\": []}").unwrap_err();
        assert!(
            error.to_string().contains("missing field `format`"),
            "{error}"
        );
        assert_eq!(
            Circuit::from_json("{\"format\": 7}").unwrap_err(),
            ReadError::Newer(7)
        );
        let error = Circuit::from_json("{\"format\": 1,").unwrap_err();
        assert!(error.to_string().contains("line 1"), "{error}");
    }
}
