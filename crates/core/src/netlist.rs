//! A SPICE netlist from a circuit: the same circuit gives the same text,
//! byte for byte, so a run can be kept under its hash.
//!
//! The text is the circuit alone: its models, its supplies, what drives
//! its input, what loads its output, and its components. It has no
//! analysis and no `.end`; whoever runs it adds those.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;

use crate::circuit::{
    Circuit, Component, ControlKind, Problem, Setting, Taper, Termination, Unit, kind_named,
    parse_quantity, parse_transformer, split_reference,
};
use crate::models::{Library, ModelKind};

/// The least resistance of a potentiometer's track, at either end.
pub const POT_END: f64 = 1.0;
/// A closed and an open switch contact.
pub const SWITCH_ON: f64 = 0.01;
pub const SWITCH_OFF: f64 = 1e9;
/// What holds a pin that is left unconnected on purpose.
const OPEN_PIN: f64 = 1e9;
/// A logarithmic potentiometer has a tenth of its resistance at half its
/// rotation.
pub const LOG_BASE: f64 = 81.0;
/// What a transformer is taken to be where its value does not say: its
/// primary inductance puts the low corner here, its windings lose this
/// share of each impedance, and this much of the flux is shared. They
/// are ours, the figures of one output transformer for a pair of valves
/// and right for no other: a value states its own (`40H`, `rp=`, `rs=`,
/// `k=`, `kh=`; `docs/circuit-file.md`), and each stated one is used.
pub(crate) const TRANSFORMER_CORNER: f64 = 16.9;
pub(crate) const PRIMARY_LOSS: f64 = 0.0265;
pub(crate) const SECONDARY_LOSS: f64 = 0.05;
pub(crate) const COUPLING: f64 = 0.9995;
pub(crate) const HALVES_COUPLING: f64 = 0.9997;

/// Where a core is taken to saturate when its part states only what it
/// is rated for: at this many times the flux of its rated power at its
/// lowest rated frequency. It is ours, a guess at the room a maker
/// leaves over the rating, and is said wherever it is used: a part's
/// own `saturation_flux`, or a value's `sat=`, is used in its place.
pub(crate) const KNEE_OVER_RATED: f64 = 1.5;

/// What a name in the netlist stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Component(String),
    Port(String),
    Probe(String),
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Component(reference) => write!(f, "{reference}"),
            Self::Port(name) => write!(f, "the port {name}"),
            Self::Probe(name) => write!(f, "the probe {name}"),
        }
    }
}

/// From the netlist's names back to the circuit's. Every key is in small
/// letters, as ngspice prints names.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NameMap {
    /// Node to net.
    pub nodes: BTreeMap<String, String>,
    /// A node that is inside something, to what it is inside.
    pub inner: BTreeMap<String, Origin>,
    /// Element to what it is, or is part of.
    pub elements: BTreeMap<String, Origin>,
    /// Probe to what to read: `v(out)`, `v(pa,pb)`, `i(v_sense_idle)`.
    pub probes: BTreeMap<String, String>,
    /// Input port to the source that drives it.
    pub inputs: BTreeMap<String, String>,
    /// Output port to its node.
    pub outputs: BTreeMap<String, String>,
    /// Net to the components on it, in the circuit's order.
    pub on: BTreeMap<String, Vec<String>>,
    /// Supply port to its source.
    pub supplies: BTreeMap<String, String>,
    /// Where the current into a component's pins was asked for: the
    /// component to each pin, the node outside it, and the source whose
    /// current is the current into the pin.
    pub pins: BTreeMap<String, Vec<(String, String, String)>>,
}

impl NameMap {
    /// The node of a net.
    pub fn node_of(&self, net: &str) -> Option<&str> {
        self.nodes
            .iter()
            .find(|(_, name)| name.as_str() == net)
            .map(|(node, _)| node.as_str())
    }

    /// The net a node is, as ngspice names it: `out`, `V(out)`.
    pub fn net_of(&self, node: &str) -> Option<&str> {
        self.nodes.get(&bare(node)).map(String::as_str)
    }

    /// What an element or a node inside something belongs to, as ngspice
    /// names it: `q1`, `d.x_u1a.dhi`, `x_v1a.e1`, `v(rv1_w)`.
    pub fn origin_of(&self, name: &str) -> Option<&Origin> {
        let name = bare(name);
        if let Some(origin) = self.elements.get(&name).or_else(|| self.inner.get(&name)) {
            return Some(origin);
        }
        // Inside a subcircuit: the first part that is one of ours.
        name.split(['.', ':'])
            .find_map(|part| self.elements.get(part))
    }
}

/// A name without the `v( )` or `i( )` around it, in small letters.
fn bare(name: &str) -> String {
    let name = name.trim().to_ascii_lowercase();
    match name.split_once('(') {
        Some((_, inside)) => inside.trim_end_matches(')').trim().to_owned(),
        None => name,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Netlist {
    /// Lines ending in a newline; the first is the title.
    pub text: String,
    pub map: NameMap,
    /// Whether a model in it is read only with ngspice's PSpice
    /// behaviour set, and so the whole deck is. The text says so in a
    /// line too, which makes its hash another; whoever runs it goes by
    /// this and not by the line, which a model's own text could write.
    pub pspice: bool,
}

/// 32 hexadecimal digits that are the same for the same text, here and on
/// any other computer (FNV-1a, 128 bits). It is a name for a cache, not a
/// seal.
pub fn hash_of(text: &str) -> String {
    let mut hash: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for byte in text.bytes() {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    format!("{hash:032x}")
}

impl Netlist {
    /// The hash of its text: what its runs are kept under.
    pub fn hash(&self) -> String {
        if self.pspice {
            // Another reading is another result, whatever the text.
            hash_of(&format!("{}* read as PSpice\n", self.text))
        } else {
            hash_of(&self.text)
        }
    }
}

/// How the netlist is wanted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options<'a> {
    /// What the driven input's source does, as SPICE writes it after the
    /// source's nodes. One that begins `V=` is an expression of `time`,
    /// and makes the source a behavioural one (`B`).
    pub stimulus: &'a str,
    /// The input port that is driven; the first if none is named. The
    /// others are held at nothing.
    pub input: Option<&'a str>,
    /// Whether the current into every pin of a component that is a
    /// subcircuit is to be readable, which is what its dissipation is
    /// worked out from. It puts a source of no voltage at each pin.
    pub pin_currents: bool,
    /// A volume control between the driven input's pickup and its cable:
    /// the potentiometer's resistance in ohms, and how much of it lies
    /// under the wiper, from 0 to 1. It means nothing to a source that
    /// is not a pickup.
    pub volume: Option<(f64, f64)>,
    /// The supplies switched on as a run starts: each supply port is at
    /// nothing until then and comes to its voltage over so many
    /// seconds, so that the circuit starts from nothing and not from
    /// rest. What an oscillator does is seen no other way.
    pub switched_on: Option<f64>,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Self {
            stimulus: "DC 0 AC 1",
            input: None,
            pin_currents: false,
            volume: None,
            switched_on: None,
        }
    }
}

/// A transistor's card of its own: its class's model with the figure
/// its part's record states in place of the class's.
struct Own {
    name: String,
    text: String,
    /// What was taken from the record, in words.
    said: String,
}

/// What of a bipolar transistor's card says how its gain goes with its
/// current: the gain it tends to, and the current its base takes
/// besides, which is what lowers the gain at a small current.
pub(crate) struct Gain {
    /// `BF`.
    pub(crate) forward: f64,
    /// `IS`, `ISE` and `NE`.
    saturation: f64,
    pub(crate) leak: f64,
    emission: f64,
    /// `NF`.
    ideality: f64,
}

impl Gain {
    /// Read from a card's text; nothing for one without a `BF`.
    pub(crate) fn of(text: &str) -> Option<Self> {
        let mut joined = String::new();
        for line in text.lines() {
            let line = line.trim();
            if !line.starts_with('*') {
                joined.push(' ');
                joined.push_str(line.strip_prefix('+').unwrap_or(line));
            }
        }
        let joined = joined
            .replace(['(', ')'], " ")
            .replace(" =", "=")
            .replace("= ", "=");
        let figure = |name: &str| {
            joined.split_whitespace().find_map(|word| {
                let (named, value) = word.split_once('=')?;
                named
                    .eq_ignore_ascii_case(name)
                    .then(|| crate::import::spice::number(value))
                    .flatten()
            })
        };
        Some(Self {
            forward: figure("BF").filter(|gain| *gain > 0.0)?,
            saturation: figure("IS")
                .filter(|amperes| *amperes > 0.0)
                .unwrap_or(1e-16),
            leak: figure("ISE").unwrap_or(0.0).max(0.0),
            emission: figure("NE").filter(|n| *n > 0.0).unwrap_or(1.5),
            ideality: figure("NF").filter(|n| *n > 0.0).unwrap_or(1.0),
        })
    }

    /// The figures of a card whose gain at a collector current is a
    /// given one: the whole curve moved by as much as it takes, its
    /// gain at every current, by moving both currents the base takes.
    pub(crate) fn moved_to(&self, gain: f64, amperes: f64) -> [(&'static str, f64); 2] {
        let by = gain / self.at(amperes);
        [("BF", self.forward * by), ("ISE", self.leak / by)]
    }

    /// The gain at a collector current, by the two currents the base
    /// takes: one a share of the collector's, one that grows more
    /// slowly than it. What a card says of large currents and of the
    /// collector's voltage is left out: a few parts in a hundred where
    /// a sheet states a gain.
    pub(crate) fn at(&self, amperes: f64) -> f64 {
        let leak = self.leak * (amperes / self.saturation).powf(self.ideality / self.emission);
        1.0 / (1.0 / self.forward + leak / amperes)
    }
}

/// Whether a component is a transistor a record can state a range of.
fn ranged(component: &Component) -> bool {
    matches!(component.kind.as_str(), "npn" | "pnp" | "jfet_n" | "jfet_p")
}

/// Whether a model is one that comes with the app, as it comes: a
/// class's, which stands for many parts. A maker's own model, one
/// fitted to a part, or a spread's card of one draw is not, and is run
/// as it is.
fn of_a_class(model: &crate::models::Model) -> bool {
    Library::generic()
        .get(&model.name)
        .is_some_and(|ours| ours.text == model.text)
}

/// The card of its own a transistor is run with, where its model is
/// its class's and its part's record states a range: a bipolar
/// transistor's `BF` at the middle of its gain, a JFET's `VTO` and
/// `BETA` at the middles of its cut-off voltage and saturation current
/// ([`crate::parts::Ranges::middle`]). `BF` is the gain a model tends
/// to; what it has at a given current is a little under it.
fn own(component: &Component, library: &Library) -> Option<Own> {
    use crate::parts::Ranges;
    use crate::results::eng;
    if crate::reduced::device_of(&component.kind) == Some("opamp") {
        return own_opamp(component, library);
    }
    if !ranged(component) {
        return None;
    }
    let part = component.part.as_deref()?;
    let ranges = library.ranges(part)?;
    let model = library.get(component.model.as_deref()?)?;
    if !of_a_class(model) {
        return None;
    }
    let mut figures = Vec::new();
    let mut said = Vec::new();
    if let Some(gain) = ranges.gain {
        let middle = Ranges::middle(gain);
        let at = ranges.gain_at.unwrap_or(Ranges::GAIN_AT);
        figures.extend(Gain::of(&model.text)?.moved_to(middle, at));
        said.push(format!(
            "a gain of {middle:.0} at {}, the middle by ratio of the {:.0} to {:.0} its part \
             {part} states{}",
            eng(at, "A"),
            gain.0,
            gain.1,
            if ranges.gain_at.is_some() {
                " for that current"
            } else {
                ", which does not say at what current (that one is ours)"
            }
        ));
        if let Some(whose) = library.whose(part, &["gain_min", "gain_max"]) {
            said.push(format!("which are {whose}"));
        }
    }
    if let (Some(idss), Some(cut_off)) = (ranges.idss, ranges.cut_off) {
        let (amperes, volts) = (Ranges::middle(idss), Ranges::middle(cut_off));
        // A depletion JFET's VTO is negative for either channel.
        figures.push(("VTO", -volts));
        figures.push(("BETA", amperes / (volts * volts)));
        said.push(format!(
            "a saturation current of {} and a cut-off voltage of {}, the middles by ratio of \
             the {} to {} and the {} to {} its part {part} states",
            eng(amperes, "A"),
            eng(volts, "V"),
            eng(idss.0, "A"),
            eng(idss.1, "A"),
            eng(cut_off.0, "V"),
            eng(cut_off.1, "V"),
        ));
        if let Some(whose) = library.whose(
            part,
            &["idss_min", "idss_max", "vgs_off_min", "vgs_off_max"],
        ) {
            said.push(format!("which are {whose}"));
        }
    }
    if figures.is_empty() {
        return None;
    }
    let name = own_name(&model.name, &component.reference);
    let text = crate::spread::card_text(&model.text, &name, &figures)?;
    Some(Own {
        name,
        text,
        said: format!(
            "{} with {}, and the rest of it {}'s, a model of its class",
            component.reference,
            said.join(", ")
                .replacen(", a saturation", " and a saturation", 1),
            model.name
        ),
    })
}

/// The name of a component's own model of its class's.
fn own_name(model: &str, reference: &str) -> String {
    format!(
        "{model}_OF_{}",
        reference
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            })
            .collect::<String>()
    )
}

/// The figures of an op-amp model that comes with the app, read from
/// its lines, by the names a record has for them: the models are all
/// of one form, one pole with an input stage that may run out of
/// current. Nothing for a model of another form (the ideal one). One
/// with no slew limit has no `slew`.
fn opamp_of_class(text: &str) -> Option<BTreeMap<&'static str, f64>> {
    use crate::import::spice::number;
    let mut lines = BTreeMap::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if let Some(first) = words.next() {
            lines.insert(first.to_ascii_lowercase(), words.collect::<Vec<_>>());
        }
    }
    let last = |name: &str| lines.get(name)?.last().and_then(|word| number(word));
    let (across, pole) = (last("rp")?, last("cp")?);
    // Either a stage that runs out of current, `I=most*tanh(k*V(..))`,
    // or one that does not, a transconductance.
    let (transconductance, most) = match lines.get("bg1") {
        Some(words) => {
            let (most, rest) = words.last()?.strip_prefix("I=")?.split_once("*tanh(")?;
            let (most, slope) = (number(most)?, number(rest.split_once('*')?.0)?);
            (most * slope, Some(most))
        }
        None => (last("g1")?, None),
    };
    let mut figures = BTreeMap::from([
        ("gbw", transconductance / (core::f64::consts::TAU * pole)),
        ("aol", 20.0 * (across * transconductance).log10()),
        ("swing", last("vhi")? - crate::reduced::CLAMP),
        ("ib", last("ibp").unwrap_or(0.0)),
        ("rin", last("rid")?),
        ("cin", last("cid").unwrap_or(0.0)),
        ("rout", last("ro")?),
    ]);
    if let Some(most) = most {
        figures.insert("slew", most / pole / 1e6);
    }
    figures
        .values()
        .all(|value| value.is_finite())
        .then_some(figures)
}

/// Why an op-amp whose model is its class's is run with that as it
/// is, in words; nothing for one that is given a model of its own.
fn opamp_as_class(component: &Component, library: &Library) -> Option<String> {
    let Some(part) = component.part.as_deref() else {
        return Some("no part is chosen".to_owned());
    };
    let Some(stated) = library.opamp(part) else {
        return Some(if library.knows(part) {
            format!("the part {part} is no op-amp in the catalogue")
        } else {
            format!("the part {part} is not in the catalogue")
        });
    };
    if stated.is_empty() {
        return Some(format!(
            "the part {part} states none of an op-amp's figures"
        ));
    }
    let model = library.get(component.model.as_deref()?)?;
    (!stated.contains_key("slew") && !opamp_of_class(&model.text)?.contains_key("slew")).then(
        || {
            format!(
                "the part {part} states no slew rate, and its class's model has none to take \
                 in its place"
            )
        },
    )
}

/// The model of its own an op-amp is run with, where its model is its
/// class's and its part's record states any of an op-amp's figures:
/// one written from the record's figures, with the class's for those
/// the record does not state, and each said by whose it is.
fn own_opamp(component: &Component, library: &Library) -> Option<Own> {
    let part = component.part.as_deref()?;
    let model = library.get(component.model.as_deref()?)?;
    if !of_a_class(model) {
        return None;
    }
    let class = opamp_of_class(&model.text)?;
    let stated = library.opamp(part).filter(|stated| !stated.is_empty())?;
    let (mut params, mut own_, mut classes) = (BTreeMap::new(), Vec::new(), Vec::new());
    let stated_names: Vec<&str> = stated.keys().copied().collect();
    let whose = library
        .whose(part, &stated_names)
        .map_or(String::new(), |whose| format!(" ({whose})"));
    for (name, unit) in crate::reduced::taken("opamp") {
        let (value, said) = match (stated.get(name), class.get(name)) {
            (Some(value), _) => (*value, &mut own_),
            (None, Some(value)) => (*value, &mut classes),
            (None, None) => continue,
        };
        // Nothing is said of a current or a capacitance of the class's
        // that is none.
        if value > 0.0 || stated.contains_key(name) {
            let called = match *name {
                "gbw" => "a gain-bandwidth of",
                "slew" => "a slew rate of",
                "aol" => "a gain of",
                "swing" => "an output that stops short of each supply by",
                "ib" => "an input current of",
                "rin" => "an input resistance of",
                "cin" => "an input capacitance of",
                "rout" => "an output resistance of",
                other => other,
            };
            let figure = crate::reduced::figure(name, value, unit);
            let written = figure
                .split_once(' ')
                .map_or(figure.as_str(), |(_, rest)| rest);
            // Which way an input current flows is the record's, or
            // assumed and said to be.
            let way = match (
                *name == "ib" && value > 0.0,
                library.input_current_out(part),
            ) {
                (false, _) => "",
                (true, Some(true)) => " out of each input",
                (true, Some(false)) => " into each input",
                (true, None) => {
                    " (taken to flow into each input: its record does not say which way)"
                }
            };
            said.push(format!("{called} {written}{way}"));
        }
        let value = if *name == "ib" && library.input_current_out(part) == Some(true) {
            -value
        } else {
            value
        };
        params.insert((*name).to_owned(), num(value));
    }
    if !params.contains_key("slew") {
        return None;
    }
    let name = own_name(&model.name, &component.reference);
    let text = crate::reduced::Reduced {
        device: "opamp".to_owned(),
        params,
        ..crate::reduced::Reduced::default()
    }
    .card(&name)
        + "\n";
    Some(Own {
        name,
        text,
        said: format!(
            "{} with {}, as its part {part} states{whose}{}",
            component.reference,
            own_.join(", "),
            if classes.is_empty() {
                String::new()
            } else {
                format!(
                    ", and with {} of {}, a model of its class",
                    classes.join(", "),
                    model.name
                )
            }
        ),
    })
}

/// The model a transistor is run with in place of its class's, where
/// its part's record states a range ([`transistors_said`] says which
/// these are): the class's under the transistor's own name, with the
/// record's figure in it. Nothing for a component that is run with the
/// model it names.
pub fn own_model(component: &Component, library: &Library) -> Option<crate::models::Model> {
    let card = own(component, library)?;
    let of = library.get(component.model.as_deref()?)?;
    Some(crate::models::Model {
        name: card.name,
        text: card.text,
        ..of.clone()
    })
}

/// Whose figures each transistor of a circuit is run with, in
/// sentences: its part's own where the record states a range, its
/// class's where the record states none or no part is chosen, and a
/// model of its own as that is. Nothing for a circuit with none.
pub fn transistors_said(circuit: &Circuit, library: &Library) -> Vec<String> {
    // Those that share a model and a reason are said together: a power
    // amplifier has fifty of one class with no part chosen.
    fn put(into: &mut Vec<(String, Vec<String>)>, what: String, reference: &str) {
        match into.iter_mut().find(|(one, _)| *one == what) {
            Some((_, references)) => references.push(reference.to_owned()),
            None => into.push((what, vec![reference.to_owned()])),
        }
    }
    let together = |of: Vec<(String, Vec<String>)>| -> Vec<String> {
        of.into_iter()
            .map(|(what, references)| format!("{} as {what}", references.join(", ")))
            .collect()
    };
    let (mut own_, mut class, mut theirs) = (Vec::new(), Vec::new(), Vec::new());
    for component in &circuit.components {
        let opamp = crate::reduced::device_of(&component.kind) == Some("opamp");
        if !opamp && !ranged(component) {
            continue;
        }
        let reference = &component.reference;
        let Some(model) = component.model.as_deref().and_then(|m| library.get(m)) else {
            continue;
        };
        if let Some(card) = own(component, library) {
            own_.push(card.said);
        } else if opamp {
            // An op-amp of another form than the class's (the ideal
            // one, which is of no part) is run as it is.
            match opamp_as_class(component, library)
                .filter(|_| of_a_class(model) && opamp_of_class(&model.text).is_some())
            {
                Some(why) => put(&mut class, format!("{}: {why}", model.name), reference),
                None => put(&mut theirs, model.name.clone(), reference),
            }
        } else if of_a_class(model) {
            let what = if component.kind.starts_with("jfet") {
                "saturation current and cut-off voltage"
            } else {
                "gain"
            };
            let why = match component.part.as_deref() {
                Some(part) if library.knows(part) => {
                    format!("the part {part} states no range of {what}")
                }
                Some(part) => format!("the part {part} is not in the catalogue"),
                None => "no part is chosen".to_owned(),
            };
            put(&mut class, format!("{}: {why}", model.name), reference);
        } else {
            put(&mut theirs, model.name.clone(), reference);
        }
    }
    let (class, theirs) = (together(class), together(theirs));
    let ranges = circuit
        .components
        .iter()
        .any(|component| ranged(component) && own(component, library).is_some());
    let mut said = Vec::new();
    if !own_.is_empty() {
        said.push(format!(
            "run with their parts' own figures: {}.{}",
            own_.join("; "),
            if ranges {
                " A part is anywhere in its range, and a spread draws it: this is the one \
                 point a single run takes"
            } else {
                ""
            }
        ));
    }
    if !class.is_empty() {
        said.push(format!(
            "run with their class's figures, which are not the part's: {}",
            class.join("; ")
        ));
    }
    if !theirs.is_empty() {
        said.push(format!(
            "run with a model of their own, as it is: {}",
            theirs.join("; ")
        ));
    }
    said
}

/// The capacitors and inductors of a circuit that are written with a
/// resistance their part states, in a sentence; nothing where there is
/// none.
pub fn passives_said(circuit: &Circuit, library: &Library) -> Option<String> {
    let said: Vec<String> = circuit
        .components
        .iter()
        .filter(|component| {
            matches!(
                component.kind.as_str(),
                "capacitor" | "capacitor_polarized" | "inductor"
            )
        })
        .filter_map(|component| {
            let part = component.part.as_deref()?;
            let passive = library.passive(part)?;
            Some(format!(
                "{} with {}, as its part {part} states",
                component.reference,
                passive.said(&component.kind)
            ))
        })
        .collect();
    (!said.is_empty()).then(|| {
        format!(
            "run with what their parts state besides a value: {}. A resistance is the same at \
             every frequency and temperature here, which an ESR is not",
            said.join("; ")
        )
    })
}

/// A transformer's windings as they are simulated: what its value
/// says, then what the record of its part states, then ours.
struct Wound {
    henries: f64,
    primary_ohms: f64,
    secondary_ohms: f64,
    coupling: f64,
    /// Where its core saturates, in volt-seconds across the whole
    /// primary, and who says so; none where nobody does.
    knee: Option<(f64, Knee)>,
    /// What of those the part's record gave, in words.
    from_part: Vec<String>,
}

/// Who says where a core saturates.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Knee {
    /// The value's `sat=`.
    Value,
    /// The part's `saturation_flux`.
    Part,
    /// Ours over the flux of the part's rating: its power in watts at
    /// its frequency in hertz.
    Rated(f64, f64),
}

impl Wound {
    fn of(read: &crate::circuit::Transformer, part: Option<&str>, library: &Library) -> Self {
        let record = part
            .and_then(|part| library.wound(part))
            .copied()
            .unwrap_or_default();
        let mut from_part = Vec::new();
        let mut pick =
            |own: Option<f64>, record: Option<f64>, ours: f64, what: &str, unit: &str| match (
                own, record,
            ) {
                (Some(own), _) => own,
                (None, Some(stated)) => {
                    from_part.push(format!("{what} of {}", crate::results::eng(stated, unit)));
                    stated
                }
                (None, None) => ours,
            };
        let henries = pick(
            read.henries,
            record.henries,
            read.primary / (TAU * TRANSFORMER_CORNER),
            "a primary",
            "H",
        );
        let primary_ohms = pick(
            read.primary_ohms,
            record.primary_ohms,
            read.primary * PRIMARY_LOSS,
            "a primary winding",
            "Ω",
        );
        let secondary_ohms = pick(
            read.secondary_ohms,
            record.secondary_ohms,
            read.secondary * SECONDARY_LOSS,
            "a secondary winding",
            "Ω",
        );
        // A leakage inductance is what the primary measures with the
        // secondary shorted: the primary's, times one less the
        // coupling squared. One that is not under the primary's own is
        // no leakage of this transformer and is left.
        let coupling = match (read.coupling, record.leakage) {
            (Some(own), _) => own,
            (None, Some(leakage)) if leakage < henries => {
                from_part.push(format!(
                    "a leakage inductance of {}",
                    crate::results::eng(leakage, "H")
                ));
                (1.0 - leakage / henries).sqrt()
            }
            _ => COUPLING,
        };
        // The flux of a rating: the crest of the volts its power puts
        // across the primary's impedance, over the angular frequency.
        let knee = match (read.knee, record.knee, record.rated) {
            (Some(own), _, _) => Some((own, Knee::Value)),
            (None, Some(stated), _) => Some((stated, Knee::Part)),
            (None, None, Some((watts, hertz))) => Some((
                KNEE_OVER_RATED * (2.0 * watts * read.primary).sqrt() / (TAU * hertz),
                Knee::Rated(watts, hertz),
            )),
            (None, None, None) => None,
        };
        Self {
            henries,
            primary_ohms,
            secondary_ohms,
            coupling,
            knee,
            from_part,
        }
    }
}

/// The transformers and speaker loads of a circuit that are run with
/// what the record of their part states, in sentences; and the speaker
/// loads that name a part whose record states nothing of a speaker.
pub fn records_said(circuit: &Circuit, library: &Library) -> Vec<String> {
    let mut said = Vec::new();
    let wound: Vec<String> = circuit
        .components
        .iter()
        .filter(|component| component.kind == "transformer")
        .filter_map(|component| {
            let read = component.value.as_deref().and_then(parse_transformer)?;
            let part = component.part.as_deref()?;
            let wound = Wound::of(&read, Some(part), library);
            (!wound.from_part.is_empty()).then(|| {
                format!(
                    "{} with {}, as its part {part} states",
                    component.reference,
                    wound.from_part.join(", ")
                )
            })
        })
        .collect();
    if !wound.is_empty() {
        said.push(format!("run as wound: {}", wound.join("; ")));
    }
    for component in &circuit.components {
        if component.kind != "transformer" {
            continue;
        }
        let Some(read) = component.value.as_deref().and_then(parse_transformer) else {
            continue;
        };
        let part = component.part.as_deref();
        let Some((flux, who)) = Wound::of(&read, part, library).knee else {
            continue;
        };
        let part = part.unwrap_or_default();
        let whose = match who {
            Knee::Value => "as its value states".to_owned(),
            Knee::Part => format!("as its part {part} states"),
            Knee::Rated(watts, hertz) => format!(
                "which is {KNEE_OVER_RATED} times, a figure of ours and not the part's, the flux \
                 of the {} at {} its part {part} is rated for into {}",
                crate::results::eng(watts, "W"),
                crate::results::eng(hertz, "Hz"),
                crate::results::eng(read.primary, "Ω"),
            ),
        };
        said.push(format!(
            "{}'s core saturates: it takes twice the current its primary's inductance says at \
             {} across the whole primary, {whose}. How it bends there is ours, a cube of the \
             flux; it has no hysteresis, holds no magnetism and loses nothing",
            component.reference,
            crate::results::eng(flux, "V·s"),
        ));
    }
    for port in &circuit.ports {
        let Some(load) = port.load.as_ref().filter(|load| load.kind == "speaker") else {
            continue;
        };
        let Some(part) = load.part.as_deref() else {
            continue;
        };
        let Some(record) = library.driver(part) else {
            said.push(format!(
                "the load of {} names the part {part}, and the catalogue has no speaker of that \
                 id that states a figure: it is run as the usual speaker of its impedance",
                port.name
            ));
            continue;
        };
        let mut figures = Vec::new();
        let eng = crate::results::eng;
        if let Some(ohms) = record.re {
            figures.push(format!("a voice coil of {}", eng(ohms, "Ω")));
        }
        if let (None, Some(henries)) = (&load.inductance, record.le) {
            figures.push(format!("{} of inductance", eng(henries, "H")));
        }
        if let (None, Some(hertz)) = (&load.resonance, record.fs) {
            figures.push(format!("a resonance at {}", eng(hertz, "Hz")));
        }
        if let (None, Some(q)) = (&load.q, record.qms) {
            figures.push(format!("a Q of {q} there"));
        }
        if let Some(ohms) = record.cone_ohms() {
            figures.push(format!("{} more at its peak", eng(ohms, "Ω")));
        }
        if !figures.is_empty() {
            said.push(format!(
                "the load of {} is the speaker {part}, with {} as its record states; what the \
                 load says of itself goes first, and the rest is the usual speaker's",
                port.name,
                figures.join(", ")
            ));
        }
    }
    said
}

/// The potentiometers of a circuit whose track is run as their value
/// or their part states it is made, in a sentence; nothing where none
/// states anything.
pub fn tracks_said(circuit: &Circuit, library: &Library) -> Option<String> {
    let said: Vec<String> = circuit
        .components
        .iter()
        .filter(|component| matches!(component.kind.as_str(), "potentiometer" | "trimmer"))
        .filter_map(|component| {
            let part = component.part.as_deref();
            let track = track(component.value.as_deref()?, part, library)?;
            let who = |stated: Stated| match (stated, part) {
                (Stated::Part, Some(part)) => format!("as its part {part} states"),
                _ => "as its value states".to_owned(),
            };
            let mut parts = Vec::new();
            if let Some((mid, stated)) = track.mid {
                parts.push(format!(
                    "{:.0} % of its track under the wiper at half a turn, {}",
                    mid * 100.0,
                    who(stated)
                ));
            }
            if let Some(stated) = track.end_stated {
                parts.push(format!(
                    "{} left at each end, {}",
                    crate::results::eng(track.end, "Ω"),
                    who(stated)
                ));
            }
            (!parts.is_empty())
                .then(|| format!("{} with {}", component.reference, parts.join(" and ")))
        })
        .collect();
    (!said.is_empty()).then(|| {
        format!(
            "run as made: {}. Between its ends and its middle a track is taken to follow an \
             exponential curve, which a real one does only nearly",
            said.join("; ")
        )
    })
}

/// A speaker as it is simulated: a voice coil's resistance and
/// inductance, then the cone's resonance as a resistor, an inductor and a
/// capacitor side by side.
struct Speaker {
    coil_ohms: f64,
    coil_henries: f64,
    cone_ohms: f64,
    cone_henries: f64,
    cone_farads: f64,
}

/// What a speaker is taken to be where its load does not say, for one
/// of 8 Ω and scaled to another's impedance: its voice coil's resistance
/// and inductance, the resistance its cone's resonance adds, where the
/// cone resonates and how sharply. They are ours, the figures of one
/// twelve-inch guitar loudspeaker and right for no other: a load states
/// its own `inductance`, `resonance` and `q` (`docs/circuit-file.md`).
const SPEAKER_COIL_OHMS: f64 = 6.4;
const SPEAKER_COIL_HENRIES: f64 = 0.6e-3;
const SPEAKER_CONE_OHMS: f64 = 40.0;
const SPEAKER_CONE_HENRIES: f64 = 18e-3;
const SPEAKER_CONE_FARADS: f64 = 350e-6;

impl Speaker {
    /// A driver of this nominal impedance: what its load says of it,
    /// then what the record of the part it names states, and the usual
    /// for the rest.
    fn of(ohms: f64, load: &Termination, library: &Library) -> Self {
        let record = load
            .part
            .as_deref()
            .and_then(|part| library.driver(part))
            .copied()
            .unwrap_or_default();
        // The record's, in the words a load says its own in.
        let stated = Termination {
            inductance: load.inductance.clone(),
            resonance: load
                .resonance
                .clone()
                .or_else(|| record.fs.map(|hertz| format!("{hertz}Hz"))),
            q: load.q.clone().or_else(|| record.qms.map(|q| q.to_string())),
            ..Termination::default()
        };
        let mut speaker = Self::usual(ohms, &stated, record.cone_ohms());
        if let Some(ohms) = record.re {
            speaker.coil_ohms = ohms;
        }
        if let (None, Some(henries)) = (&load.inductance, record.le) {
            speaker.coil_henries = henries;
        }
        speaker
    }

    /// The same from a load alone, with what the cone's resonance adds
    /// at its peak where a record states it.
    fn usual(ohms: f64, load: &Termination, cone: Option<f64>) -> Self {
        let scale = ohms / 8.0;
        let usual_ohms = SPEAKER_CONE_OHMS * scale;
        let cone_ohms = cone.unwrap_or(usual_ohms);
        let (usual_henries, usual_farads) =
            (SPEAKER_CONE_HENRIES * scale, SPEAKER_CONE_FARADS / scale);
        // The cone as the amplifier sees it is a resistor, an inductor
        // and a capacitor side by side: they resonate at
        // 1 / (2 pi sqrt(L C)) with a Q of R sqrt(C / L).
        let hertz = load
            .resonance
            .as_deref()
            .and_then(|text| parse_quantity(text, Unit::Hertz))
            .unwrap_or_else(|| 1.0 / (TAU * (usual_henries * usual_farads).sqrt()));
        let q = load
            .q
            .as_deref()
            .and_then(|text| text.parse::<f64>().ok())
            .unwrap_or_else(|| usual_ohms * (usual_farads / usual_henries).sqrt());
        let (cone_henries, cone_farads) =
            if load.resonance.is_none() && load.q.is_none() && cone.is_none() {
                // Nothing said: the usual, to the digit.
                (usual_henries, usual_farads)
            } else {
                (cone_ohms / (TAU * hertz * q), q / (TAU * hertz * cone_ohms))
            };
        Self {
            coil_ohms: SPEAKER_COIL_OHMS * scale,
            coil_henries: load
                .inductance
                .as_deref()
                .and_then(|text| parse_quantity(text, Unit::Henry))
                .unwrap_or(SPEAKER_COIL_HENRIES * scale),
            cone_ohms,
            cone_henries,
            cone_farads,
        }
    }
}

/// The impedance of a load as the netlist has it, at a frequency: its
/// real and imaginary parts in ohms. `None` for a load with no
/// resistance written.
pub fn load_impedance(
    load: &crate::circuit::Termination,
    frequency: f64,
    library: &Library,
) -> Option<(f64, f64)> {
    let ohms = parse_quantity(load.resistance.as_deref()?, Unit::Ohm)?;
    let omega = TAU * frequency;
    // One over a complex number.
    let over = |(re, im): (f64, f64)| {
        let size = re * re + im * im;
        (re / size, -im / size)
    };
    if load.kind == "speaker" {
        let speaker = Speaker::of(ohms, load, library);
        let cone = over((
            1.0 / speaker.cone_ohms,
            omega * speaker.cone_farads - 1.0 / (omega * speaker.cone_henries),
        ));
        return Some((
            speaker.coil_ohms + cone.0,
            omega * speaker.coil_henries + cone.1,
        ));
    }
    let farads = load
        .capacitance
        .as_deref()
        .and_then(|text| parse_quantity(text, Unit::Farad))
        .unwrap_or(0.0);
    Some(over((1.0 / ohms, omega * farads)))
}

/// A number as SPICE reads it, to nine digits: the same on every
/// computer, whatever its arithmetic does with the last ones.
pub fn num(value: f64) -> String {
    let written = format!("{value:.8e}");
    match written.split_once('e') {
        Some((digits, power)) if digits.contains('.') => {
            let digits = digits.trim_end_matches('0').trim_end_matches('.');
            format!("{digits}e{power}")
        }
        _ => written,
    }
}

/// How far along its track a potentiometer's wiper is, from pin 1.
#[cfg(test)]
pub(crate) fn travel(turn: f64, taper: Taper) -> f64 {
    travel_to(turn, taper, LOG_BASE)
}

/// The same for a logarithmic track that is the logarithm to `base`.
fn travel_to(turn: f64, taper: Taper, base: f64) -> f64 {
    let log = |turn: f64| (base.powf(turn) - 1.0) / (base - 1.0);
    match taper {
        Taper::Linear => turn,
        Taper::Logarithmic => log(turn),
        Taper::ReverseLogarithmic => 1.0 - log(1.0 - turn),
    }
}

/// A potentiometer as it is simulated: its track, the law its wiper
/// follows, and what is left at each end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    pub ohms: f64,
    /// The taper its value names.
    pub named: Taper,
    /// The law: a taper, and what a logarithmic one is the logarithm
    /// to. They are the named taper and [`LOG_BASE`] unless a mid-point
    /// is stated, and then whatever puts that share of the track under
    /// the wiper at half its rotation.
    pub taper: Taper,
    pub base: f64,
    /// The stated share of the track between pin 1 and the wiper at
    /// half its rotation, and who states it.
    pub mid: Option<(f64, Stated)>,
    /// The least either part of the track is, in ohms, and who states
    /// it; [`POT_END`] where nobody does.
    pub end: f64,
    pub end_stated: Option<Stated>,
}

/// Who states a figure of a potentiometer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stated {
    /// The component's own value: `mid=`, `end=`.
    Value,
    /// The record of the part chosen for it.
    Part,
}

impl Track {
    /// How far along the track the wiper is, from pin 1, at a rotation
    /// from 0 to 1.
    pub fn along(&self, turn: f64) -> f64 {
        travel_to(turn, self.taper, self.base)
    }

    /// The share at half a turn, as it is simulated.
    pub fn half(&self) -> f64 {
        self.along(0.5)
    }
}

/// The law that puts `mid` of a track under the wiper at half its
/// rotation: an exponential one, as the usual logarithmic track is
/// taken to be, to the base that gives it. A real track is two or
/// three straight pieces of carbon and follows no such curve exactly:
/// the ends and the middle are right, and between them it is near.
fn law(mid: f64) -> (Taper, f64) {
    if (mid - 0.5).abs() < 1e-9 {
        (Taper::Linear, LOG_BASE)
    } else if mid < 0.5 {
        (Taper::Logarithmic, ((1.0 - mid) / mid).powi(2))
    } else {
        (Taper::ReverseLogarithmic, (mid / (1.0 - mid)).powi(2))
    }
}

/// A potentiometer as it is simulated, from its value, the part chosen
/// for it and what the catalogue's parts state. The value's own
/// figures go before the part's; what neither states is ours.
pub fn track(value: &str, part: Option<&str>, library: &Library) -> Option<Track> {
    let pot = crate::circuit::parse_pot_made(value)?;
    let record = part.and_then(|part| library.track(part));
    let mid = pot
        .mid
        .map(|mid| (mid, Stated::Value))
        .or_else(|| Some((record?.mid?, Stated::Part)));
    let end = pot
        .end
        .map(|end| (end, Stated::Value))
        .or_else(|| Some((record?.end?, Stated::Part)));
    let (taper, base) = mid.map_or((pot.taper, LOG_BASE), |(mid, _)| law(mid));
    Some(Track {
        ohms: pot.ohms,
        named: pot.taper,
        taper,
        base,
        mid,
        end: end.map_or(POT_END, |(end, _)| end),
        end_stated: end.map(|(_, who)| who),
    })
}

/// Names that differ even where capitals are not told from small letters.
#[derive(Default)]
struct Names {
    taken: BTreeSet<String>,
}

impl Names {
    /// `wanted`, made of letters, digits and `_`, with a number after it
    /// if it is taken.
    fn give(&mut self, wanted: &str) -> String {
        let clean: String = wanted
            .chars()
            .map(|c| match c {
                c if c.is_ascii_alphanumeric() || c == '_' => c,
                '+' => 'p',
                '-' => 'n',
                _ => '_',
            })
            .collect();
        let mut name = clean.clone();
        let mut count = 1;
        while !self.taken.insert(name.to_ascii_lowercase()) {
            count += 1;
            name = format!("{clean}_{count}");
        }
        name
    }
}

/// Nets joined by what lets a direct current through.
struct Joined {
    parent: Vec<usize>,
}

impl Joined {
    fn find(&mut self, mut at: usize) -> usize {
        while self.parent[at] != at {
            self.parent[at] = self.parent[self.parent[at]];
            at = self.parent[at];
        }
        at
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.parent[a] = b;
    }
}

struct Writer<'a> {
    circuit: &'a Circuit,
    library: &'a Library,
    options: Options<'a>,
    /// Net to node.
    nodes: BTreeMap<&'a str, String>,
    node_names: Names,
    element_names: Names,
    map: NameMap,
    lines: Vec<String>,
    models: BTreeSet<String>,
    /// The cards of their own that transistors are run with, by name.
    cards: BTreeMap<String, String>,
    problems: Vec<Problem>,
    /// Component to the node that stands in for its first pin, where a
    /// probe reads the current through it.
    sensed: BTreeMap<&'a str, String>,
}

impl<'a> Writer<'a> {
    fn refuse(&mut self, at: impl Into<String>, message: impl Into<String>) {
        self.problems.push(Problem {
            at: at.into(),
            message: message.into(),
        });
    }

    /// An element's name: the reference itself where it starts with the
    /// letter SPICE wants, that letter before it otherwise.
    fn element(&mut self, letter: char, name: &str, origin: Origin) -> String {
        let wanted = if name
            .chars()
            .next()
            .is_some_and(|first| first.eq_ignore_ascii_case(&letter))
        {
            name.to_owned()
        } else {
            format!("{letter}_{name}")
        };
        let given = self.element_names.give(&wanted);
        self.map.elements.insert(given.to_ascii_lowercase(), origin);
        given
    }

    /// A node inside something.
    fn inner(&mut self, wanted: &str, origin: Origin) -> String {
        let given = self.node_names.give(&wanted.to_ascii_lowercase());
        self.map.inner.insert(given.clone(), origin);
        given
    }

    fn node(&self, net: &str) -> String {
        self.nodes
            .get(net)
            .cloned()
            .unwrap_or_else(|| "0".to_owned())
    }

    /// The node on a pin. A pin left unconnected on purpose gets a node
    /// of its own, held by a large resistance so that it has a voltage.
    fn pin(&mut self, component: &'a Component, pin: &str) -> String {
        match component.pins.get(pin) {
            Some(Some(net)) => self.node(net),
            _ => {
                let origin = Origin::Component(component.reference.clone());
                let node = self.inner(&format!("nc_{}_{pin}", component.reference), origin.clone());
                let name = self.element('R', &format!("nc_{}_{pin}", component.reference), origin);
                self.lines
                    .push(format!("{name} {node} 0 {}", num(OPEN_PIN)));
                node
            }
        }
    }

    /// The setting of a control, by its device.
    fn setting(&self, reference: &str) -> Option<&'a Setting> {
        let device = split_reference(reference).map_or(reference, |(device, _)| device);
        self.circuit
            .controls
            .iter()
            .find(|control| control.reference == device)
            .map(|control| &control.setting)
    }

    fn ports(&mut self) {
        let circuit = self.circuit;
        let mut first_input = true;
        for port in &circuit.ports {
            let origin = Origin::Port(port.name.clone());
            let node = self.node(&port.net);
            let ohms = |text: &Option<String>| {
                text.as_deref()
                    .and_then(|text| parse_quantity(text, Unit::Ohm))
            };
            match port.kind.as_str() {
                "supply" => {
                    let volts = port
                        .voltage
                        .as_deref()
                        .and_then(|text| parse_quantity(text, Unit::Volt))
                        .unwrap_or(0.0);
                    let name = self.element('V', &format!("V_{}", port.name), origin.clone());
                    self.map.supplies.insert(port.name.clone(), name.clone());
                    // Switched on, it is at nothing where the run
                    // starts and at its voltage a moment after.
                    let gives = match self.options.switched_on {
                        None => format!("DC {}", num(volts)),
                        Some(rise) => format!("PWL(0 0 {} {})", num(rise), num(volts)),
                    };
                    match ohms(&port.resistance).filter(|ohms| *ohms > 0.0) {
                        None => self.lines.push(format!("{name} {node} 0 {gives}")),
                        Some(ohms) => {
                            let behind = self.inner(&format!("{}_emf", port.name), origin.clone());
                            self.lines.push(format!("{name} {behind} 0 {gives}"));
                            let series = self.element('R', &format!("R_{}", port.name), origin);
                            self.lines
                                .push(format!("{series} {behind} {node} {}", num(ohms)));
                        }
                    }
                }
                "input" => {
                    let Some(source) = &port.source else { continue };
                    let driven = match self.options.input {
                        Some(input) => input == port.name,
                        None => std::mem::take(&mut first_input),
                    };
                    let stimulus = if driven {
                        self.options.stimulus
                    } else {
                        "DC 0"
                    };
                    let letter = if stimulus.starts_with("V=") { 'B' } else { 'V' };
                    let name =
                        self.element(letter, &format!("{letter}_{}", port.name), origin.clone());
                    self.map.inputs.insert(port.name.clone(), name.clone());
                    let resistance = ohms(&source.resistance).filter(|ohms| *ohms > 0.0);
                    let inductance = source
                        .inductance
                        .as_deref()
                        .and_then(|text| parse_quantity(text, Unit::Henry))
                        .filter(|henries| *henries > 0.0);
                    // The source, then what is in series with it, to the net.
                    let mut series = Vec::new();
                    if let Some(ohms) = resistance {
                        series.push(('R', ohms));
                    }
                    if let Some(henries) = inductance.filter(|_| source.kind == "pickup") {
                        series.push(('L', henries));
                    }
                    // They end at the net, or at the top of a volume
                    // control whose wiper is the net.
                    let volume = self
                        .options
                        .volume
                        .filter(|_| driven && source.kind == "pickup");
                    let end = match volume {
                        Some(_) => self.inner(&format!("{}_hot", port.name), origin.clone()),
                        None => node.clone(),
                    };
                    let mut from = if series.is_empty() {
                        end.clone()
                    } else {
                        self.inner(&format!("{}_emf", port.name), origin.clone())
                    };
                    self.lines.push(format!("{name} {from} 0 {stimulus}"));
                    let last = series.len().saturating_sub(1);
                    for (index, (letter, value)) in series.into_iter().enumerate() {
                        let to = if index == last {
                            end.clone()
                        } else {
                            self.inner(&format!("{}_coil", port.name), origin.clone())
                        };
                        let part = self.element(
                            letter,
                            &format!("{letter}_{}", port.name),
                            origin.clone(),
                        );
                        self.lines
                            .push(format!("{part} {from} {to} {}", num(value)));
                        from = to;
                    }
                    if let Some((pot, at)) = volume {
                        let ground = "0".to_owned();
                        // No part of it is nothing: a wiper at an end
                        // still has the track's contact under it.
                        for (what, a, b, ohms) in [
                            ("over", &end, &node, pot * (1.0 - at)),
                            ("under", &node, &ground, pot * at),
                        ] {
                            let part = self.element(
                                'R',
                                &format!("R_{}_volume_{what}", port.name),
                                origin.clone(),
                            );
                            self.lines
                                .push(format!("{part} {a} {b} {}", num(ohms.max(1e-3))));
                        }
                    }
                    if let Some(farads) = source
                        .capacitance
                        .as_deref()
                        .and_then(|text| parse_quantity(text, Unit::Farad))
                    {
                        let part = self.element('C', &format!("C_{}", port.name), origin);
                        self.lines.push(format!("{part} {node} 0 {}", num(farads)));
                    }
                }
                "output" => {
                    self.map.outputs.insert(port.name.clone(), node.clone());
                    let Some(load) = &port.load else { continue };
                    let Some(ohms) = ohms(&load.resistance) else {
                        continue;
                    };
                    if load.kind == "speaker" {
                        // A voice coil and the cone's resonance, scaled
                        // from an 8 ohm driver to this impedance.
                        let speaker = Speaker::of(ohms, load, self.library);
                        let coil = self.inner(&format!("{}_coil", port.name), origin.clone());
                        let cone = self.inner(&format!("{}_cone", port.name), origin.clone());
                        for (letter, what, from, to, value) in [
                            ('R', "coil", &node, &coil, speaker.coil_ohms),
                            ('L', "coil", &coil, &cone, speaker.coil_henries),
                            ('R', "cone", &cone, &"0".to_owned(), speaker.cone_ohms),
                            ('L', "cone", &cone, &"0".to_owned(), speaker.cone_henries),
                            ('C', "cone", &cone, &"0".to_owned(), speaker.cone_farads),
                        ] {
                            let part = self.element(
                                letter,
                                &format!("{letter}_{}_{what}", port.name),
                                origin.clone(),
                            );
                            self.lines
                                .push(format!("{part} {from} {to} {}", num(value)));
                        }
                    } else {
                        let part = self.element('R', &format!("R_{}", port.name), origin.clone());
                        self.lines.push(format!("{part} {node} 0 {}", num(ohms)));
                        if let Some(farads) = load
                            .capacitance
                            .as_deref()
                            .and_then(|text| parse_quantity(text, Unit::Farad))
                        {
                            let part = self.element('C', &format!("C_{}", port.name), origin);
                            self.lines.push(format!("{part} {node} 0 {}", num(farads)));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The model a component is simulated with, if the library has it and
    /// it is of the right sort: `Ok(true)` for a subcircuit.
    fn model(&mut self, component: &'a Component, device: &[&str], pins: usize) -> Option<bool> {
        let reference = &component.reference;
        let phrase = kind_named(&component.kind).map_or("a component", |kind| kind.phrase);
        let Some(name) = component.model.as_deref() else {
            self.refuse(
                format!("{reference}.model"),
                format!("{reference} has no model, and {phrase} cannot be simulated without one"),
            );
            return None;
        };
        let Some(model) = self.library.get(name) else {
            let mut message =
                format!("the model {name} of {reference} is not in the model library");
            // A part the library has a generic model of the class of.
            let like: Vec<&str> = self
                .library
                .like(name)
                .into_iter()
                .filter(|model| model.about.kinds.contains(&component.kind))
                .map(|model| model.name.as_str())
                .collect();
            if !like.is_empty() {
                message.push_str(&format!(
                    "; {} is a generic model of its class, or import the part's own",
                    like.join(" or ")
                ));
            }
            self.refuse(format!("{reference}.model"), message);
            return None;
        };
        let fits = match (&model.kind, &model.pins) {
            (ModelKind::Device(kind), _) => device.contains(&kind.as_str()),
            (ModelKind::Subcircuit(has), None) => has.len() == pins,
            (ModelKind::Subcircuit(has), Some(map)) => {
                crate::models::check_pins(&component.kind, has.len(), map).is_ok()
            }
        };
        if !fits {
            let is = match &model.kind {
                ModelKind::Device(kind) => format!("a .model of type {kind}"),
                ModelKind::Subcircuit(has) => format!("a subcircuit with {} pins", has.len()),
            };
            let wants = if device.is_empty() {
                format!("a subcircuit with {pins} pins")
            } else {
                format!(
                    "a .model of type {}, or a subcircuit with {pins} pins",
                    device.join(" or ")
                )
            };
            self.refuse(
                format!("{reference}.model"),
                format!("the model {name} is {is}; {reference} is {phrase} and needs {wants}"),
            );
            return None;
        }
        self.models.insert(model.name.to_ascii_uppercase());
        Some(matches!(model.kind, ModelKind::Subcircuit(_)))
    }

    /// An op-amp's supply pin: its own, or that of another section of the
    /// same device.
    fn shared_pin(&mut self, component: &'a Component, pin: &str) -> String {
        if let Some(Some(net)) = component.pins.get(pin) {
            return self.node(net);
        }
        let device = split_reference(&component.reference).map(|(device, _)| device);
        let other = self.circuit.components.iter().find_map(|other| {
            let same = split_reference(&other.reference).map(|(device, _)| device) == device;
            match other.pins.get(pin) {
                Some(Some(net)) if same && other.kind == component.kind => Some(net.as_str()),
                _ => None,
            }
        });
        match other {
            Some(net) => self.node(net),
            None => {
                self.refuse(
                    format!("{}.pins.{pin}", component.reference),
                    format!(
                        "no section of {} has its {pin} pin connected, so it has no supply",
                        device.unwrap_or(&component.reference)
                    ),
                );
                "0".to_owned()
            }
        }
    }

    fn component(&mut self, component: &'a Component) {
        let reference = component.reference.as_str();
        let origin = Origin::Component(reference.to_owned());
        let Some(kind) = kind_named(&component.kind) else {
            return;
        };
        let value = component.value.as_deref().unwrap_or_default();
        // Two-pin parts with a value, and devices with a model, are one
        // element with the pins in the kind's order.
        let mut nodes: Vec<String> = Vec::new();
        let listed: &[&str] = match kind.name {
            "pentode" => &["p", "g2", "g1", "k"],
            "opamp" => &["+", "-"],
            _ => kind.pins,
        };
        for (index, pin) in listed.iter().enumerate() {
            let node = match self.sensed.get(reference) {
                Some(node) if index == 0 => node.clone(),
                _ => self.pin(component, pin),
            };
            nodes.push(node);
        }
        let plain = |letter: char, unit: Unit, writer: &mut Self, nodes: &[String]| {
            let Some(amount) = parse_quantity(value, unit) else {
                return;
            };
            // What its part states of it besides its value: a
            // resistance in series, on a node of its own, and one
            // across the whole.
            let passive = match (letter, component.part.as_deref()) {
                ('C' | 'L', Some(part)) => writer.library.passive(part).copied(),
                _ => None,
            }
            .unwrap_or_default();
            let name = writer.element(letter, reference, origin.clone());
            let far = match passive.series {
                Some(ohms) => {
                    let what = if letter == 'L' { "dcr" } else { "esr" };
                    let inside = writer.inner(&format!("{reference}_{what}"), origin.clone());
                    let series =
                        writer.element('R', &format!("{reference}_{what}"), origin.clone());
                    writer
                        .lines
                        .push(format!("{series} {inside} {} {}", nodes[1], num(ohms)));
                    inside
                }
                None => nodes[1].clone(),
            };
            writer
                .lines
                .push(format!("{name} {} {far} {}", nodes[0], num(amount)));
            if let Some(ohms) = passive.across {
                let across = writer.element('R', &format!("{reference}_leak"), origin.clone());
                writer
                    .lines
                    .push(format!("{across} {} {} {}", nodes[0], nodes[1], num(ohms)));
            }
        };
        let device = |letter: char, types: &[&str], writer: &mut Self, mut nodes: Vec<String>| {
            let Some(subcircuit) = writer.model(component, types, nodes.len()) else {
                return;
            };
            let mut model = component.model.as_deref().unwrap_or_default().to_owned();
            // A transistor whose part states its range, or an op-amp
            // whose part states its figures, is run with a model of
            // its own, and not with its class's as it is.
            if let Some(card) = own(component, writer.library) {
                model.clone_from(&card.name);
                writer.cards.insert(card.name, card.text);
            }
            let model = model.as_str();
            let letter = if subcircuit { 'X' } else { letter };
            if subcircuit && writer.options.pin_currents {
                // The pins in the order of the nodes.
                let pins = listed.iter().copied().chain(["v+", "v-", "out"]);
                let mut read = Vec::new();
                for (node, pin) in nodes.iter_mut().zip(pins) {
                    let inside = writer.inner(&format!("{reference}_{pin}_in"), origin.clone());
                    let source =
                        writer.element('V', &format!("V_pin_{reference}_{pin}"), origin.clone());
                    writer.lines.push(format!("{source} {node} {inside} DC 0"));
                    let outside = std::mem::replace(node, inside);
                    read.push((pin.to_owned(), outside, source.to_ascii_lowercase()));
                }
                writer.map.pins.insert(reference.to_owned(), read);
            }
            if subcircuit && let Some(model) = writer.library.get(model) {
                // In the model's order, where it is not ours.
                let ours: Vec<&str> = listed.iter().copied().chain(["v+", "v-", "out"]).collect();
                nodes = model.nodes(&ours[..nodes.len().min(ours.len())], &nodes);
            }
            if letter == 'M' {
                // The body is on the source.
                nodes.push(nodes[2].clone());
            }
            let name = writer.element(letter, reference, origin.clone());
            writer
                .lines
                .push(format!("{name} {} {model}", nodes.join(" ")));
        };
        match kind.name {
            "resistor" => plain('R', Unit::Ohm, self, &nodes),
            "capacitor" | "capacitor_polarized" => plain('C', Unit::Farad, self, &nodes),
            "inductor" => plain('L', Unit::Henry, self, &nodes),
            "voltage_source" | "current_source" => {
                let (letter, unit) = if kind.name == "voltage_source" {
                    ('V', Unit::Volt)
                } else {
                    ('I', Unit::Ampere)
                };
                if let Some(amount) = parse_quantity(value, unit) {
                    let name = self.element(letter, reference, origin);
                    self.lines
                        .push(format!("{name} {} DC {}", nodes.join(" "), num(amount)));
                }
            }
            "potentiometer" | "trimmer" => {
                let Some(track) = track(value, component.part.as_deref(), self.library) else {
                    return;
                };
                let ohms = track.ohms;
                let turn = match self.setting(reference) {
                    Some(Setting::Rotation(turn)) => turn.clamp(0.0, 1.0),
                    _ => 0.5,
                };
                let along = track.along(turn);
                for (end, from, to, share) in [("lo", 0, 1, along), ("hi", 1, 2, 1.0 - along)] {
                    let name = self.element('R', &format!("{reference}_{end}"), origin.clone());
                    self.lines.push(format!(
                        "{name} {} {} {}",
                        nodes[from],
                        nodes[to],
                        num(share * ohms + track.end)
                    ));
                }
            }
            "switch_spst" | "switch_spdt" => {
                let position = match self.setting(reference) {
                    Some(Setting::Position(position)) => position.as_str(),
                    _ => match kind.control {
                        Some(ControlKind::Positions(positions)) => positions[0],
                        _ => "",
                    },
                };
                let contacts: &[(&str, usize, usize, &str)] = if kind.name == "switch_spst" {
                    &[("", 0, 1, "on")]
                } else {
                    &[("_1", 0, 1, "1"), ("_2", 0, 2, "2")]
                };
                for (suffix, from, to, closed_at) in contacts {
                    let name = self.element('R', &format!("{reference}{suffix}"), origin.clone());
                    let ohms = if position == *closed_at {
                        SWITCH_ON
                    } else {
                        SWITCH_OFF
                    };
                    self.lines.push(format!(
                        "{name} {} {} {}",
                        nodes[*from],
                        nodes[*to],
                        num(ohms)
                    ));
                }
            }
            "transformer" => self.transformer(component, &nodes),
            "diode" | "led" | "zener" => device('D', &["D"], self, nodes),
            "npn" => device('Q', &["NPN"], self, nodes),
            "pnp" => device('Q', &["PNP"], self, nodes),
            "jfet_n" => device('J', &["NJF"], self, nodes),
            "jfet_p" => device('J', &["PJF"], self, nodes),
            "mosfet_n" => device('M', &["NMOS"], self, nodes),
            "mosfet_p" => device('M', &["PMOS"], self, nodes),
            "opamp" => {
                // Non-inverting, inverting, V+, V-, output.
                nodes.push(self.shared_pin(component, "v+"));
                nodes.push(self.shared_pin(component, "v-"));
                nodes.push(self.pin(component, "out"));
                device('X', &[], self, nodes);
            }
            "triode" | "pentode" | "rectifier_tube" => device('X', &[], self, nodes),
            _ => {}
        }
    }

    /// Coupled windings with their resistance: a primary in one piece or
    /// in halves about its centre tap, and the same of the secondary.
    fn transformer(&mut self, component: &'a Component, nodes: &[String]) {
        let reference = component.reference.as_str();
        let origin = Origin::Component(reference.to_owned());
        let Some(read) = component.value.as_deref().and_then(parse_transformer) else {
            return;
        };
        let wound = Wound::of(&read, component.part.as_deref(), self.library);
        let (primary, secondary) = (read.primary, read.secondary);
        let henries = wound.henries;
        let (between, halves) = (
            wound.coupling,
            read.halves_coupling.unwrap_or(HALVES_COUPLING),
        );
        let tap = |pin: &str| match component.pins.get(pin) {
            Some(Some(net)) => Some(self.node(net)),
            _ => None,
        };
        let sides = [
            (
                "p",
                &nodes[0],
                &nodes[1],
                tap("pct"),
                henries,
                wound.primary_ohms,
            ),
            (
                "s",
                &nodes[2],
                &nodes[3],
                tap("sct"),
                henries * secondary / primary,
                wound.secondary_ohms,
            ),
        ];
        // Each winding: its name, and which side it is of.
        let mut windings: Vec<(String, &str)> = Vec::new();
        // Each winding's current as a core that saturates reads it: the
        // two ends of its resistance, and what a volt across it adds to
        // the flux the whole primary links.
        let mut read_at: Vec<(String, String, f64)> = Vec::new();
        let mut unread: Vec<String> = Vec::new();
        for (side, start, end, tap, henries, ohms) in sides {
            // A half has a quarter of the whole's inductance.
            let pieces: Vec<(String, String, String, f64, f64)> = match tap {
                None => vec![(side.to_owned(), start.clone(), end.clone(), henries, ohms)],
                Some(tap) => vec![
                    (
                        format!("{side}1"),
                        start.clone(),
                        tap.clone(),
                        henries / 4.0,
                        ohms / 2.0,
                    ),
                    (
                        format!("{side}2"),
                        tap,
                        end.clone(),
                        henries / 4.0,
                        ohms / 2.0,
                    ),
                ],
            };
            for (piece, from, to, henries, ohms) in pieces {
                let coil = self.element('L', &format!("L_{reference}_{piece}"), origin.clone());
                if ohms > 0.0 {
                    let between = self.inner(&format!("{reference}_{piece}"), origin.clone());
                    let loss = self.element('R', &format!("R_{reference}_{piece}"), origin.clone());
                    self.lines
                        .push(format!("{coil} {from} {between} {}", num(henries)));
                    self.lines
                        .push(format!("{loss} {between} {to} {}", num(ohms)));
                    // The turns of a winding against the primary's are
                    // as the roots of their inductances.
                    read_at.push((between, to, (wound.henries * henries).sqrt() / ohms));
                } else {
                    unread.push(coil.clone());
                    // A winding said to have no resistance is its coil
                    // and nothing in series.
                    self.lines
                        .push(format!("{coil} {from} {to} {}", num(henries)));
                }
                windings.push((coil, side));
            }
        }
        let mut count = 0;
        for first in 0..windings.len() {
            for second in first + 1..windings.len() {
                count += 1;
                let same_side = windings[first].1 == windings[second].1;
                let name = self.element('K', &format!("K_{reference}_{count}"), origin.clone());
                self.lines.push(format!(
                    "{name} {} {} {}",
                    windings[first].0,
                    windings[second].0,
                    num(if same_side { halves } else { between })
                ));
            }
        }
        let Some((knee, _)) = wound.knee else {
            return;
        };
        if !unread.is_empty() {
            self.refuse(
                reference,
                format!(
                    "{reference}'s core is said to saturate, and a winding of it is said to \
                     have no resistance: the flux in the core is read from the current of \
                     each winding, through its resistance. Give `rp=` and `rs=` over 0, or \
                     leave them out"
                ),
            );
            return;
        }
        // The flux the whole primary links, as a voltage: each
        // winding's current, by its turns, into one ohm.
        let flux = self.inner(&format!("{reference}_flux"), origin.clone());
        for (count, (from, to, gain)) in read_at.iter().enumerate() {
            let name = self.element(
                'G',
                &format!("G_{reference}_flux{}", count + 1),
                origin.clone(),
            );
            self.lines
                .push(format!("{name} 0 {flux} {from} {to} {}", num(*gain)));
        }
        let into = self.element('R', &format!("R_{reference}_flux"), origin.clone());
        self.lines.push(format!("{into} {flux} 0 1"));
        // What the core takes beyond what the windings' inductance
        // says: as much again at the knee, and by the cube of the flux.
        let name = self.element('B', &format!("B_{reference}_core"), origin);
        self.lines.push(format!(
            "{name} {} {} I={}*V({flux})*V({flux})*V({flux})",
            nodes[0],
            nodes[1],
            num(1.0 / (wound.henries * knee * knee))
        ));
    }

    /// Refuses every group of nets that nothing holds at a voltage: a
    /// direct current has no way from them to the ground.
    fn floating(&mut self) {
        let circuit = self.circuit;
        let nets: Vec<&str> = self.nodes.keys().copied().collect();
        let index: BTreeMap<&str, usize> = nets
            .iter()
            .enumerate()
            .map(|(at, net)| (*net, at))
            .collect();
        let ground = nets.len();
        let mut joined = Joined {
            parent: (0..=ground).collect(),
        };
        for (net, node) in &self.nodes {
            if node == "0" {
                joined.join(index[net], ground);
            }
        }
        for port in &circuit.ports {
            let held = match port.kind.as_str() {
                "supply" => true,
                "input" => port.source.is_some(),
                _ => port.load.is_some(),
            };
            if let (true, Some(at)) = (held, index.get(port.net.as_str())) {
                joined.join(*at, ground);
            }
        }
        for component in &circuit.components {
            let at = |pin: &str| match component.pins.get(pin) {
                Some(Some(net)) => index.get(net.as_str()).copied(),
                _ => None,
            };
            // Pins a direct current passes between, and pins the model
            // itself holds.
            let (groups, held): (&[&[&str]], &[&str]) = match component.kind.as_str() {
                "resistor" | "inductor" | "voltage_source" | "switch_spst" => {
                    (&[&["1", "2", "+", "-"]], &[])
                }
                "potentiometer" | "trimmer" => (&[&["1", "2", "3"]], &[]),
                "switch_spdt" => (&[&["c", "1", "2"]], &[]),
                "transformer" => (&[&["p1", "pct", "p2"], &["s1", "sct", "s2"]], &[]),
                "diode" | "led" | "zener" => (&[&["a", "k"]], &[]),
                "npn" | "pnp" => (&[&["c", "b", "e"]], &[]),
                "jfet_n" | "jfet_p" => (&[&["d", "g", "s"]], &[]),
                "mosfet_n" | "mosfet_p" => (&[&["d", "s"]], &[]),
                "opamp" => (&[&["+", "-"]], &["out", "v+", "v-"]),
                "triode" => (&[&["p", "g", "k"]], &[]),
                "pentode" => (&[&["p", "g2", "g1", "k"]], &[]),
                "rectifier_tube" => (&[&["p1", "p2", "k"]], &[]),
                _ => (&[], &[]),
            };
            for group in groups {
                let mut there = group.iter().filter_map(|pin| at(pin));
                if let Some(first) = there.next() {
                    for other in there {
                        joined.join(first, other);
                    }
                }
            }
            for pin in held {
                if let Some(at) = at(pin) {
                    joined.join(at, ground);
                }
            }
        }
        let held = joined.find(ground);
        let mut islands: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
        for (at, net) in nets.iter().enumerate() {
            let root = joined.find(at);
            if root != held {
                islands.entry(root).or_default().push(net);
            }
        }
        let mut islands: Vec<Vec<&str>> = islands.into_values().collect();
        islands.sort();
        for island in islands {
            let mut on: Vec<&str> = circuit
                .components
                .iter()
                .filter(|component| {
                    component
                        .pins
                        .values()
                        .flatten()
                        .any(|net| island.contains(&net.as_str()))
                })
                .map(|component| component.reference.as_str())
                .collect();
            on.sort_by(|a, b| crate::circuit::natural_order(a, b));
            let (what, verb) = if island.len() == 1 {
                (format!("the net {}", island[0]), "floats")
            } else {
                (format!("the nets {}", island.join(", ")), "float")
            };
            self.refuse(
                format!("nets.{}", island[0]),
                format!(
                    "{what} {verb}: no direct current can reach the ground from there, so the \
                     voltage is not defined. On it: {}. Give it a resistor to ground or to a \
                     net that has one",
                    on.join(", ")
                ),
            );
        }
    }
}

/// The netlist of a circuit, or everything that keeps it from being
/// simulated, each with the component or net it is about.
pub fn netlist(
    circuit: &Circuit,
    library: &Library,
    options: Options<'_>,
) -> Result<Netlist, Vec<Problem>> {
    // What is wrong with the circuit itself comes first: a netlist of a
    // circuit with an open pin would only say so less clearly.
    let problems = circuit.problems();
    if !problems.is_empty() {
        return Err(problems);
    }
    let mut writer = Writer {
        circuit,
        library,
        options,
        nodes: BTreeMap::new(),
        node_names: Names::default(),
        element_names: Names::default(),
        map: NameMap::default(),
        lines: Vec::new(),
        models: BTreeSet::new(),
        cards: BTreeMap::new(),
        problems: Vec::new(),
        sensed: BTreeMap::new(),
    };
    // The ground is node 0; every other net keeps its name where SPICE
    // can read it.
    writer.node_names.give("0");
    // ngspice reads `gnd` as node 0 too, whatever a deck means by it: a
    // net of that name that is not the ground gets another node, or it
    // would be tied to the ground by its name alone.
    writer.node_names.give("gnd");
    let ground: BTreeSet<&str> = circuit
        .nets
        .iter()
        .filter(|net| net.class == "ground")
        .map(|net| net.name.as_str())
        .collect();
    if ground.is_empty() {
        // The checks let a circuit wait for its ground; a simulation
        // cannot.
        return Err(vec![Problem {
            at: "nets".to_owned(),
            message: "there is no ground net, and every voltage is measured from one; give \
                      a net the class ground"
                .to_owned(),
        }]);
    }
    let mut nets: BTreeSet<&str> = circuit.nets.iter().map(|net| net.name.as_str()).collect();
    nets.extend(
        circuit
            .components
            .iter()
            .flat_map(|component| component.pins.values().flatten().map(String::as_str)),
    );
    nets.extend(circuit.ports.iter().map(|port| port.net.as_str()));
    for net in nets {
        let node = if ground.contains(net) {
            "0".to_owned()
        } else {
            let node = writer.node_names.give(&net.to_ascii_lowercase());
            writer.map.nodes.insert(node.clone(), net.to_owned());
            node
        };
        writer.nodes.insert(net, node);
    }
    for component in &circuit.components {
        for net in component.pins.values().flatten() {
            let on = writer.map.on.entry(net.clone()).or_default();
            if on.last() != Some(&component.reference) {
                on.push(component.reference.clone());
            }
        }
    }
    writer.floating();

    let title: String = if circuit.name.trim().is_empty() {
        "circuit".to_owned()
    } else {
        // One line, of what can be shown: a title is a comment's text.
        crate::scene::showable(&circuit.name.replace(char::is_control, " "))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    writer.lines.push("* Supplies, source and load".to_owned());
    writer.ports();

    // A probe of a current reads a source of no voltage in series with
    // the component's first pin.
    for probe in &circuit.probes {
        let origin = Origin::Probe(probe.name.clone());
        if let Some(net) = &probe.net {
            let plus = writer.node(net);
            let reads = match &probe.minus {
                Some(minus) => format!("v({plus},{})", writer.node(minus)),
                None => format!("v({plus})"),
            };
            writer.map.probes.insert(probe.name.clone(), reads);
        } else if let Some(through) = &probe.through {
            let Some(component) = circuit.components.iter().find(|c| &c.reference == through)
            else {
                continue;
            };
            let Some(first) = kind_named(&component.kind).and_then(|kind| kind.pins.first()) else {
                continue;
            };
            if writer.sensed.contains_key(through.as_str()) {
                continue;
            }
            let outside = writer.pin(component, first);
            let inside = writer.inner(&format!("{through}_sense"), origin.clone());
            let name = writer.element('V', &format!("V_sense_{}", probe.name), origin);
            writer.lines.push(format!("{name} {outside} {inside} DC 0"));
            writer.map.probes.insert(
                probe.name.clone(),
                format!("i({})", name.to_ascii_lowercase()),
            );
            writer.sensed.insert(component.reference.as_str(), inside);
        }
    }
    // A second probe through the same component reads the first's source.
    for probe in &circuit.probes {
        if let (Some(through), false) =
            (&probe.through, writer.map.probes.contains_key(&probe.name))
        {
            let other = circuit.probes.iter().find_map(|other| {
                (other.through.as_ref() == Some(through))
                    .then(|| writer.map.probes.get(&other.name).cloned())
                    .flatten()
            });
            if let Some(reads) = other {
                writer.map.probes.insert(probe.name.clone(), reads);
            }
        }
    }

    writer.lines.push("* Components".to_owned());
    for component in &circuit.components {
        writer.component(component);
    }
    if !writer.problems.is_empty() {
        return Err(writer.problems);
    }

    let mut text = format!("* {title}\n");
    let models = library.with_needs(writer.models.iter().map(String::as_str));
    let pspice: Vec<&str> = models
        .iter()
        .filter(|model| model.about.dialect == crate::models::PSPICE)
        .map(|model| model.name.as_str())
        .collect();
    if !pspice.is_empty() {
        text.push_str(&format!(
            "* Read as PSpice (ngbehavior={}), for {}\n",
            crate::models::PSPICE_BEHAVIOR,
            pspice.join(", ")
        ));
    }
    let pspice = !pspice.is_empty();
    if !models.is_empty() {
        text.push_str("* Models\n");
        for model in models {
            text.push_str(&model.text);
        }
    }
    if !writer.cards.is_empty() {
        text.push_str("* Models of parts: a class's, with what the part's record states\n");
        for card in writer.cards.values() {
            text.push_str(card);
        }
    }
    for line in &writer.lines {
        text.push_str(line);
        text.push('\n');
    }
    Ok(Netlist {
        text,
        map: writer.map,
        pspice,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short_and_the_same_everywhere() {
        for (value, written) in [
            (4700.0, "4.7e3"),
            (1.0, "1e0"),
            (22e-9, "2.2e-8"),
            (-46.0, "-4.6e1"),
            (0.0, "0e0"),
            (8.004_834_415_864_56, "8.00483442e0"),
            (1.0 / 3.0, "3.33333333e-1"),
        ] {
            assert_eq!(num(value), written);
        }
    }

    #[test]
    fn a_logarithmic_track_has_a_tenth_at_half_way() {
        for (turn, taper, along) in [
            (0.0, Taper::Logarithmic, 0.0),
            (0.5, Taper::Logarithmic, 0.1),
            (1.0, Taper::Logarithmic, 1.0),
            (0.5, Taper::ReverseLogarithmic, 0.9),
            (0.3, Taper::Linear, 0.3),
        ] {
            assert!(
                (travel(turn, taper) - along).abs() < 1e-12,
                "{turn} {taper:?}"
            );
        }
    }

    /// A track is the named taper and ours unless its value or its
    /// part's record states how it is made; the value goes first.
    #[test]
    fn a_track_is_as_its_value_or_its_part_states_it_is_made() {
        use crate::parts::Part;
        let part = |id: &str, params: &[(&str, &str)]| Part {
            id: id.to_owned(),
            kind: "potentiometer".to_owned(),
            params: params
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            ..Part::default()
        };
        let library = Library::default().with_parts(&[
            part("A-15", &[("taper_mid", "15%"), ("end_resistance", "20")]),
            part(
                "A-RANGE",
                &[("taper_mid_min", "10%"), ("taper_mid_max", "25%")],
            ),
            part("PLAIN", &[("taper", "A")]),
        ]);
        // As written, nothing is stated: the law is what it was.
        for taper in ["lin", "log", "revlog"] {
            let value = format!("100k {taper}");
            let usual = track(&value, Some("PLAIN"), &library).unwrap();
            assert_eq!(
                (usual.mid, usual.end, usual.end_stated),
                (None, POT_END, None)
            );
            for turn in [0.0, 0.3, 0.5, 0.8, 1.0] {
                assert_eq!(
                    usual.along(turn),
                    travel(turn, usual.named),
                    "{taper} {turn}"
                );
            }
        }
        // The part's: 15 % at half a turn, whatever the turn the ends
        // are the ends, and 20 Ω is left at each.
        let made = track("100k log", Some("A-15"), &library).unwrap();
        assert_eq!(made.mid, Some((0.15, Stated::Part)));
        assert_eq!((made.end, made.end_stated), (20.0, Some(Stated::Part)));
        assert!((made.half() - 0.15).abs() < 1e-12);
        assert!(made.along(0.0).abs() < 1e-12 && (made.along(1.0) - 1.0).abs() < 1e-12);
        assert!(made.along(0.25) < made.along(0.5) && made.along(0.5) < made.along(0.75));
        // A range alone is taken at its middle.
        let ranged = track("100k log", Some("a-range"), &library).unwrap();
        assert!((ranged.half() - 0.175).abs() < 1e-12);
        assert_eq!(ranged.end, POT_END);
        // The value's own goes before the part's, each figure by itself.
        let own = track("100k log mid=22%", Some("A-15"), &library).unwrap();
        assert_eq!(own.mid, Some((0.22, Stated::Value)));
        assert!((own.half() - 0.22).abs() < 1e-12);
        assert_eq!(own.end_stated, Some(Stated::Part));
        // A reverse track, and a linear one that is not quite.
        let reverse = track("100k revlog mid=85%", None, &library).unwrap();
        assert!((reverse.half() - 0.85).abs() < 1e-12);
        assert_eq!(reverse.taper, Taper::ReverseLogarithmic);
        let linear = track("100k mid=50%", None, &library).unwrap();
        assert_eq!(linear.taper, Taper::Linear);
        assert!((linear.along(0.3) - 0.3).abs() < 1e-12);
        assert!((track("100k mid=45%", None, &library).unwrap().half() - 0.45).abs() < 1e-12);
        // 10 % is the usual logarithmic track.
        let tenth = track("100k log mid=10%", None, &library).unwrap();
        for turn in [0.2, 0.5, 0.9] {
            assert!((tenth.along(turn) - travel(turn, Taper::Logarithmic)).abs() < 1e-12);
        }
    }

    #[test]
    fn names_differ_where_capitals_do_not_count() {
        let mut names = Names::default();
        assert_eq!(names.give("out"), "out");
        assert_eq!(names.give("OUT"), "OUT_2");
        assert_eq!(names.give("B+"), "Bp");
        assert_eq!(names.give("b-"), "bn");
        assert_eq!(names.give("a.b"), "a_b");
        assert_eq!(names.give("a_b"), "a_b_2");
    }

    /// A transistor whose part states its range is run with a card of
    /// its own, its class's with the record's figure at the middle of
    /// the range; one whose part states none, or that has no part, is
    /// run with its class's as it is, and one with a model of its own
    /// with that. Each is said.
    #[test]
    fn a_transistor_is_run_with_its_parts_own_figure_and_whose_it_is_is_said() {
        let part = |id: &str, kind: &str, params: &[(&str, &str)]| crate::parts::Part {
            id: id.to_owned(),
            kind: kind.to_owned(),
            params: params
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            ..crate::parts::Part::default()
        };
        let catalogue = [
            part(
                "T1",
                "npn",
                &[
                    ("gain_min", "300"),
                    ("gain_max", "900"),
                    ("gain_at", "100u"),
                ],
            ),
            part("T2", "npn", &[("gain_min", "70")]),
            part("T3", "npn", &[("gain_min", "100"), ("gain_max", "300")]),
            part(
                "J1",
                "jfet_n",
                &[
                    ("idss_min", "0.2m"),
                    ("idss_max", "1m"),
                    ("vgs_off_min", "-1.5"),
                    ("vgs_off_max", "-0.3"),
                ],
            ),
        ];
        let own_model = ".model MAKERS NPN(IS=1f BF=123)\n";
        let library = Library::generic()
            .with(Library::parse(own_model).unwrap().models().cloned())
            .unwrap()
            .with_parts(&catalogue);
        let transistor = |reference: &str, kind: &str, model: &str, part: Option<&str>| {
            let pins = if kind == "npn" {
                r#""c": "vcc", "b": "in", "e": "gnd""#
            } else {
                r#""d": "vcc", "g": "in", "s": "gnd""#
            };
            let part = part.map_or(String::new(), |part| format!(r#""part": "{part}", "#));
            format!(
                r#"{{"ref": "{reference}", "kind": "{kind}", "model": "{model}", {part}"pins": {{{pins}}}}}"#
            )
        };
        let circuit = Circuit::from_json(&format!(
            r#"{{"format": 1, "name": "whose", "nets": [{{"name": "gnd", "class": "ground"}}],
                "components": [
                  {{"ref": "V1", "kind": "voltage_source", "value": "9", "pins": {{"+": "vcc", "-": "gnd"}}}},
                  {{"ref": "V2", "kind": "voltage_source", "value": "1", "pins": {{"+": "in", "-": "gnd"}}}},
                  {}, {}, {}, {}, {}, {}, {}]}}"#,
            transistor("Q1", "npn", "QN_SMALL", Some("T1")),
            transistor("Q2", "npn", "QN_SMALL", Some("T2")),
            transistor("Q3", "npn", "QN_SMALL", None),
            transistor("Q4", "npn", "QN_SMALL", Some("ELSEWHERE")),
            transistor("Q5", "npn", "MAKERS", Some("T1")),
            transistor("J1", "jfet_n", "JN_LOW", Some("J1")),
            transistor("Q6", "npn", "QN_GP", Some("T3")),
        ))
        .unwrap();
        let text = netlist(&circuit, &library, Options::default())
            .unwrap()
            .text;
        // Q1: the middle of 300 to 900 by ratio, 520, at the 100 µA its
        // record states, where the class's model has 272: its BF and
        // its ISE are both moved by 520 / 272. Q6: 173 at 1 mA, which
        // is ours, where its class's has 177. J1: the middles of 0.2 to
        // 1 mA and 0.3 to 1.5 V, 447 µA at 671 mV.
        assert!(
            text.contains(".model QN_SMALL_OF_Q1 NPN(IS=20f NF=1 VAF=100 ")
                && text.contains(" XTB=1.5 BF=8.61472184e2 ISE=2.61180807e-14)\n")
                && text.contains(" XTB=1.5 BF=1.95594623e2 ISE=3.06756899e-14)\n")
                && text.contains("\nQ6 vcc in 0 QN_GP_OF_Q6\n")
                && text.contains("\nQ1 vcc in 0 QN_SMALL_OF_Q1\n"),
            "{text}"
        );
        assert!(
            text.contains(".model JN_LOW_OF_J1 NJF(LAMBDA=4m ")
                && text.contains(" VTO=-6.70820393e-1 BETA=9.9380799e-4)\n")
                && text.contains("\nJ1 vcc in 0 JN_LOW_OF_J1\n"),
            "{text}"
        );
        for as_it_is in [
            "\nQ2 vcc in 0 QN_SMALL\n",
            "\nQ3 vcc in 0 QN_SMALL\n",
            "\nQ4 vcc in 0 QN_SMALL\n",
            "\nQ5 vcc in 0 MAKERS\n",
        ] {
            assert!(text.contains(as_it_is), "{text}");
        }
        assert_eq!(text.matches("_OF_").count(), 6, "{text}");
        assert_eq!(
            transistors_said(&circuit, &library),
            [
                "run with their parts' own figures: Q1 with a gain of 520 at 100 µA, the middle \
                 by ratio of the 300 to 900 its part T1 states for that current, and the rest \
                 of it QN_SMALL's, a model of its class; J1 with a saturation current of 447 \
                 µA and a cut-off voltage of 671 mV, the middles by ratio of the 200 µA to \
                 1.00 mA and the 300 mV to 1.50 V its part J1 states, and the rest of it \
                 JN_LOW's, a model of its class; Q6 with a gain of 173 at 1.00 mA, the middle \
                 by ratio of the 100 to 300 its part T3 states, which does not say at what \
                 current (that one is ours), and the rest of it QN_GP's, a model of its class. \
                 A part is anywhere in its range, and a spread draws it: this is the one point \
                 a single run takes",
                "run with their class's figures, which are not the part's: Q2 as QN_SMALL: the \
                 part T2 states no range of gain; Q3 as QN_SMALL: no part is chosen; Q4 as \
                 QN_SMALL: the part ELSEWHERE is not in the catalogue",
                "run with a model of their own, as it is: Q5 as MAKERS",
            ]
        );
        // With no catalogue nothing is the part's.
        let bare = netlist(&circuit, Library::generic(), Options::default());
        assert!(bare.is_err() || !bare.unwrap().text.contains("_OF_"));
        // A spread's card of one draw is run as it is drawn.
        let card = crate::spread::Card {
            name: "QN_SMALL_D0_Q1".to_owned(),
            of: "QN_SMALL".to_owned(),
            figures: vec![("BF", 333.0)],
        };
        let drawn = crate::spread::with_cards(&library, &[card]).unwrap();
        let mut one = circuit.clone();
        one.components[2].model = Some("QN_SMALL_D0_Q1".to_owned());
        let text = netlist(&one, &drawn, Options::default()).unwrap().text;
        assert!(text.contains("\nQ1 vcc in 0 QN_SMALL_D0_Q1\n"), "{text}");
    }

    /// An op-amp whose part states its figures is run with a model of
    /// its own written from them, with its class's for the ones the
    /// record does not state, and whose each is is said; one with no
    /// part, or the ideal one, is run as it is.
    #[test]
    fn an_opamp_is_run_with_its_parts_own_figures_and_whose_each_is_is_said() {
        let seed = crate::parts::seed();
        let library = Library::generic().clone().with_parts(&seed);
        let opamp = |reference: &str, model: &str, part: Option<&str>| {
            let part = part.map_or(String::new(), |part| format!(r#""part": "{part}", "#));
            format!(
                r#"{{"ref": "{reference}", "kind": "opamp", "model": "{model}", {part}"pins": {{"+": "in", "-": "{reference}o", "out": "{reference}o", "v+": "vcc", "v-": "vee"}}}}"#
            )
        };
        let circuit = Circuit::from_json(&format!(
            r#"{{"format": 1, "name": "whose", "nets": [{{"name": "gnd", "class": "ground"}}],
                "components": [
                  {{"ref": "V1", "kind": "voltage_source", "value": "15", "pins": {{"+": "vcc", "-": "gnd"}}}},
                  {{"ref": "V2", "kind": "voltage_source", "value": "15", "pins": {{"+": "gnd", "-": "vee"}}}},
                  {{"ref": "V3", "kind": "voltage_source", "value": "1", "pins": {{"+": "in", "-": "gnd"}}}},
                  {}, {}, {}, {}, {}]}}"#,
            opamp("U1a", "OPAMP_JFET", Some("TL072")),
            opamp("U2", "OPAMP_LOWNOISE", Some("NE5532")),
            opamp("U3", "OPAMP_AUDIO", Some("NJM4558")),
            opamp("U4", "OPAMP_JFET", None),
            opamp("U5", "OPAMP_IDEAL", Some("TL072")),
        ))
        .unwrap();
        let text = netlist(&circuit, &library, Options::default())
            .unwrap()
            .text;
        // The TL072's: 5.25 MHz and 20 V/µs, where its class's model
        // has 3 MHz and 13 V/µs; the class's input capacitance, which
        // the record does not state.
        for has in [
            ".subckt OPAMP_JFET_OF_U1A inp inn vp vn out\nRid inp inn 1e12\nCid inp inn 3e-12\n\
             Ibp inp 0 6.5e-11\nIbn inn 0 6.5e-11\n",
            "\nBg1 mid x I=1.06e-3*tanh(1.64933614e0*V(inp,inn))\nRp x mid 1.14126095e8\n\
             Cp x mid 5.3e-11\nVhi vp chi 2.1e0\n",
            "\nRo xo out 1.25e2\n.ends OPAMP_JFET_OF_U1A\n.subckt OPAMP_LOWNOISE_OF_U2 ",
            "\nX_U1a in u1ao vcc vee u1ao OPAMP_JFET_OF_U1A\n",
            "\nX_U2 in u2o vcc vee u2o OPAMP_LOWNOISE_OF_U2\n",
            "\nX_U3 in u3o vcc vee u3o OPAMP_AUDIO_OF_U3\n",
            "\nX_U4 in u4o vcc vee u4o OPAMP_JFET\n",
            "\nX_U5 in u5o vcc vee u5o OPAMP_IDEAL\n",
            // The class's own are still there, for the clamp they use.
            "\n.model D_CLAMP D(",
        ] {
            assert!(text.contains(has), "{has}\n{text}");
        }
        assert_eq!(text.matches(".subckt OPAMP_").count(), 7, "{text}");
        assert_eq!(
            transistors_said(&circuit, &library),
            [
                "run with their parts' own figures: U1a with a gain-bandwidth of 5.25 MHz, a \
                 slew rate of 20.0 V/µs, a gain of 106 dB, an output that stops short of each \
                 supply by 1.50 V, an input current of 65.0 pA (taken to flow into each input: its record does not say which way), an input resistance of 1000 \
                 GΩ, an output resistance of 125 Ω, as its part TL072 states (its sheet's, read 2027-01-02), and with an \
                 input capacitance of 3.00 pF of OPAMP_JFET, a model of its class; U2 with a \
                 gain-bandwidth of 12.0 MHz, a slew rate of 5.00 V/µs, a gain of 100 dB, an \
                 input current of 200 nA (taken to flow into each input: its record does not say which way), an input resistance of 300 kΩ, as its part NE5532 \
                 states (its sheet's, read 2027-01-02), and with an output that stops short of each supply by 2.00 V, an \
                 input capacitance of 5.00 pF, an output resistance of 30.0 Ω of \
                 OPAMP_LOWNOISE, a model of its class; U3 with a gain-bandwidth of 3.00 MHz, a \
                 slew rate of 1.00 V/µs, a gain of 100 dB, an output that stops short of each \
                 supply by 2.00 V, an input current of 25.0 nA (taken to flow into each input: its record does not say which way), an input resistance of 5.00 \
                 MΩ, as its part NJM4558 states (its sheet's, read 2027-01-02), and with an input capacitance of 2.00 pF, an \
                 output resistance of 60.0 Ω of OPAMP_AUDIO, a model of its class.",
                "run with their class's figures, which are not the part's: U4 as OPAMP_JFET: \
                 no part is chosen",
                "run with a model of their own, as it is: U5 as OPAMP_IDEAL",
            ]
        );
        // The figures of each class's model are read from its own
        // lines: what the models' notes say they are.
        let class = |name: &str| opamp_of_class(&Library::generic().get(name).unwrap().text);
        let jfet = class("OPAMP_JFET").unwrap();
        assert!((jfet["gbw"] / 3e6 - 1.0).abs() < 0.01, "{jfet:?}");
        assert!((jfet["slew"] / 13.0 - 1.0).abs() < 0.01, "{jfet:?}");
        assert!(
            (jfet["aol"] - 106.0).abs() < 0.1 && jfet["swing"] == 1.5,
            "{jfet:?}"
        );
        let audio = class("OPAMP_AUDIO").unwrap();
        assert!(!audio.contains_key("slew") && (audio["aol"] - 100.0).abs() < 0.01);
        assert!(class("OPAMP_IDEAL").is_none());
        // A part that states no slew rate, on a class that has none, is
        // run with the class's as it is, and that is said.
        let mut catalogue = seed.clone();
        for part in &mut catalogue {
            if part.id == "NJM4558" {
                part.params.remove("slew");
            }
        }
        let library = Library::generic().clone().with_parts(&catalogue);
        let text = netlist(&circuit, &library, Options::default())
            .unwrap()
            .text;
        assert!(
            text.contains("\nX_U3 in u3o vcc vee u3o OPAMP_AUDIO\n"),
            "{text}"
        );
        assert_eq!(
            transistors_said(&circuit, &library)[1],
            "run with their class's figures, which are not the part's: U3 as OPAMP_AUDIO: the \
             part NJM4558 states no slew rate, and its class's model has none to take in its \
             place; U4 as OPAMP_JFET: no part is chosen"
        );
    }
}
