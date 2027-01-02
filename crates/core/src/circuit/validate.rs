//! Whether a circuit makes sense, said in words that name the component
//! and the field.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::Serialize;

use super::kind::{ControlKind, Kind, ValueRule};
use super::value::{Unit, parse_pot, parse_quantity, parse_ratio};
use super::{
    Circuit, Component, FORMAT, LOAD_KINDS, NET_CLASSES, PORT_KINDS, SOURCE_KINDS, Setting,
    Termination, closest_kind, kind_named, split_reference,
};

/// One thing wrong with a circuit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// Where: `R1.value`, `nets.vref`, `controls.RV1.setting`.
    pub at: String,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.at, self.message)
    }
}

/// `a`, `a and b`, `a, b and c`.
fn listed(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

pub(crate) fn is_rotation(rot: u16) -> bool {
    matches!(rot, 0 | 90 | 180 | 270)
}

/// As far from the sheet's origin as a place may be, either way, in grid
/// units. The figure is ours: some two thousand times as far as the
/// widest of the reference circuits reaches, so farther than any sheet
/// goes and than the layout sets things apart to measure them, and a
/// thousandth of what a place's number can hold, so that no sum the
/// drawing or the layout makes of places leaves it.
pub const FARTHEST: i32 = 1_000_000;

pub(crate) fn is_near(point: &[i32]) -> bool {
    point
        .iter()
        .all(|value| (-FARTHEST..=FARTHEST).contains(value))
}

/// What is said of a place that is too far out.
fn far(point: &[i32]) -> String {
    let written: Vec<String> = point.iter().map(i32::to_string).collect();
    format!(
        "({}) is off the sheet; a place is within {FARTHEST} of the origin either way",
        written.join(", ")
    )
}

/// A rotation that can be drawn: a file's own if it is one, and none if
/// it is not.
fn turned(rot: u16) -> u16 {
    if is_rotation(rot) { rot } else { 0 }
}

fn brought(point: &mut [i32]) {
    for value in point {
        *value = (*value).clamp(-FARTHEST, FARTHEST);
    }
}

impl Circuit {
    /// The circuit as it can be drawn. Any circuit that can be read is
    /// drawn, valid or not, so one whose file holds a rotation that is
    /// none, or a place off the sheet, is drawn with that thing not
    /// turned, or at the sheet's edge: `problems` says which, and the
    /// file is not changed by being looked at. A circuit with neither is
    /// itself.
    pub(crate) fn drawable(&self) -> std::borrow::Cow<'_, Circuit> {
        let flags = |flags: &[super::Flag]| {
            flags
                .iter()
                .all(|flag| is_rotation(flag.rot) && is_near(&flag.at))
        };
        let fine = self.components.iter().all(|component| {
            is_rotation(component.rot) && component.at.as_ref().is_none_or(|at| is_near(at))
        }) && self
            .ports
            .iter()
            .all(|port| is_rotation(port.rot) && port.at.as_ref().is_none_or(|at| is_near(at)))
            && self
                .probes
                .iter()
                .all(|probe| probe.at.as_ref().is_none_or(|at| is_near(at)))
            && self
                .nets
                .iter()
                .all(|net| net.wires.iter().all(|wire| is_near(wire)) && flags(&net.flags));
        if fine {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut copy = self.clone();
        for component in &mut copy.components {
            component.rot = turned(component.rot);
            component.at.iter_mut().for_each(|at| brought(at));
        }
        for port in &mut copy.ports {
            port.rot = turned(port.rot);
            port.at.iter_mut().for_each(|at| brought(at));
        }
        for probe in &mut copy.probes {
            probe.at.iter_mut().for_each(|at| brought(at));
        }
        for net in &mut copy.nets {
            net.wires.iter_mut().for_each(|wire| brought(wire));
            for flag in &mut net.flags {
                flag.rot = turned(flag.rot);
                brought(&mut flag.at);
            }
        }
        std::borrow::Cow::Owned(copy)
    }
}

/// A name for a net, stage, port or probe: no spaces, nothing to escape.
pub(crate) fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.'))
}

/// A text as a message or a drawing can show it: without the characters
/// that nothing shows.
fn shown(text: &str) -> String {
    crate::scene::showable(text).replace('\n', " ")
}

struct Check<'a> {
    circuit: &'a Circuit,
    problems: Vec<Problem>,
}

impl Check<'_> {
    fn report(&mut self, at: impl Into<String>, message: impl Into<String>) {
        self.problems.push(Problem {
            at: at.into(),
            message: message.into(),
        });
    }

    /// A text somebody reads: a name, a value, a part. It holds no
    /// control character: none can be shown, and one ends a line of
    /// whatever the text is written into.
    fn text(&mut self, at: impl Into<String>, text: &str, lines: bool) {
        let found = text
            .chars()
            .find(|c| c.is_control() && !(lines && *c == '\n'));
        if let Some(found) = found {
            self.report(
                at,
                format!(
                    "holds a control character (U+{:04X}), which nothing can show; write the \
                     text without it",
                    u32::from(found)
                ),
            );
        }
    }

    /// A value that must be a quantity of `unit`.
    fn quantity(&mut self, at: &str, text: &str, unit: Unit) -> Option<f64> {
        let value = parse_quantity(text, unit);
        if value.is_none() {
            // As much of it as says which it is.
            let mut brief: String = text.chars().take(24).collect();
            if brief.len() < text.len() {
                brief.push('…');
            }
            let case = if text.to_ascii_lowercase().contains("meg") {
                "; mega is M or Meg, and case matters"
            } else {
                ""
            };
            self.report(
                at,
                format!(
                    "\"{brief}\" is not a {}; write it like {}{case}",
                    unit.quantity(),
                    unit.examples()
                ),
            );
        }
        value
    }

    fn components(&mut self) {
        let circuit = self.circuit;
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        // Each device, and whether it is whole or in sections.
        let mut devices: BTreeMap<&str, (bool, bool)> = BTreeMap::new();
        // The first section of each device, and its kind.
        let mut sections: BTreeMap<&str, (&str, &Kind)> = BTreeMap::new();
        let stages: BTreeSet<&str> = circuit.stages.iter().map(|s| s.id.as_str()).collect();

        for (index, component) in circuit.components.iter().enumerate() {
            let reference = component.reference.as_str();
            let Some((device, section)) = split_reference(reference) else {
                self.report(
                    format!("components[{index}].ref"),
                    format!(
                        "\"{reference}\" is not a reference; write capital letters, a number \
                         and, for a section of a device, one small letter: R1, Q2, V1a"
                    ),
                );
                continue;
            };
            if !seen.insert(reference) {
                self.report(
                    format!("{reference}.ref"),
                    format!("there are two components called {reference}"),
                );
                continue;
            }
            let entry = devices.entry(device).or_default();
            if section.is_some() {
                entry.1 = true;
            } else {
                entry.0 = true;
            }

            let Some(kind) = kind_named(&component.kind) else {
                let hint = match closest_kind(&component.kind) {
                    Some(close) => format!("; did you mean \"{close}\"?"),
                    None => String::new(),
                };
                self.report(
                    format!("{reference}.kind"),
                    format!("\"{}\" is not a kind of component{hint}", component.kind),
                );
                continue;
            };
            if section.is_some() {
                let (first, of) = *sections.entry(device).or_insert((reference, kind));
                // One envelope may hold a triode and a pentode.
                let valves = |kind: &Kind| matches!(kind.name, "triode" | "pentode");
                if of.name != kind.name && !(valves(of) && valves(kind)) {
                    self.report(
                        format!("{reference}.kind"),
                        format!(
                            "{first} is {} and {reference} {}; the sections of one device are \
                             of one kind, but for a valve that is a triode and a pentode",
                            of.phrase, kind.phrase
                        ),
                    );
                }
            }
            self.pins(component, kind);
            self.value(component, kind);
            for (field, text) in [("value", &component.value), ("part", &component.part)] {
                if let Some(text) = text {
                    self.text(format!("{reference}.{field}"), text, false);
                }
            }
            if let Some(problem) = component
                .model
                .as_deref()
                .filter(|model| !model.is_empty())
                .and_then(crate::models::name_problem)
            {
                self.report(format!("{reference}.model"), problem);
            }
            if kind.needs_model && component.model.as_deref().is_none_or(str::is_empty) {
                self.report(
                    format!("{reference}.model"),
                    format!(
                        "missing; {} needs the model it is simulated with",
                        kind.phrase
                    ),
                );
            }
            if let Some(stage) = &component.stage
                && !stages.contains(stage.as_str())
            {
                self.report(
                    format!("{reference}.stage"),
                    format!("there is no stage \"{stage}\""),
                );
            }
            if !is_rotation(component.rot) {
                self.report(
                    format!("{reference}.rot"),
                    format!("{} is not a rotation; use 0, 90, 180 or 270", component.rot),
                );
            }
            if let Some(at) = component.at.filter(|at| !is_near(at)) {
                self.report(format!("{reference}.at"), far(&at));
            }
        }
        for (device, (whole, sections)) in devices {
            if whole && sections {
                self.report(
                    format!("{device}.ref"),
                    format!(
                        "{device} is there both whole and in sections ({device}a, …); a device \
                         is one or the other"
                    ),
                );
            }
        }
    }

    fn pins(&mut self, component: &Component, kind: &Kind) {
        let reference = &component.reference;
        for (pin, net) in &component.pins {
            if !kind.has_pin(pin) {
                self.report(
                    format!("{reference}.pins.{pin}"),
                    format!(
                        "{} has no pin \"{pin}\"; its pins are {}",
                        kind.phrase,
                        listed(kind.pins)
                    ),
                );
            } else if let Some(net) = net
                && !is_name(net)
            {
                self.report(
                    format!("{reference}.pins.{pin}"),
                    format!("\"{net}\" is not a name for a net; use letters, digits and _ - + ."),
                );
            }
        }
        for pin in kind.pins {
            if !component.pins.contains_key(*pin) {
                self.report(
                    format!("{reference}.pins.{pin}"),
                    "left open; connect it to a net, or write null to leave it unconnected \
                     on purpose",
                );
            }
        }
    }

    fn value(&mut self, component: &Component, kind: &Kind) {
        let at = format!("{}.value", component.reference);
        let text = component.value.as_deref().filter(|text| !text.is_empty());
        match (kind.value, text) {
            (ValueRule::None, _) => {}
            (ValueRule::Quantity { unit, .. }, None) => self.report(
                at,
                format!(
                    "missing; {} needs a value, such as {}",
                    kind.phrase,
                    unit.examples()
                ),
            ),
            (ValueRule::Pot, None) => self.report(
                at,
                format!("missing; {} needs a value, such as 500k log", kind.phrase),
            ),
            (ValueRule::Ratio, None) => self.report(
                at,
                "missing; a transformer needs its primary and secondary impedance, such as \
                 3.4k:8",
            ),
            (
                ValueRule::Quantity {
                    unit,
                    least,
                    most,
                    range,
                },
                Some(text),
            ) => {
                if let Some(value) = self.quantity(&at, text, unit)
                    && !(least..=most).contains(&value)
                {
                    let name = kind
                        .phrase
                        .split_once(' ')
                        .map_or(kind.phrase, |(_, name)| name);
                    self.report(
                        at,
                        format!(
                            "{text} is out of range for {} {name} ({range})",
                            article(name)
                        ),
                    );
                }
            }
            (ValueRule::Pot, Some(text)) => match parse_pot(text) {
                None => self.report(
                    at,
                    format!(
                        "\"{text}\" is not a potentiometer's value; write a resistance and, \
                         if it is not linear, its taper: 500k log, 10k, 1M revlog. After \
                         those, what is known of the part: mid=15% (from 1% to 99%), end=20 \
                         (ohms, up to 10k)"
                    ),
                ),
                Some((resistance, _)) if !(10.0..=1e7).contains(&resistance) => self.report(
                    at,
                    format!("{text} is out of range for a potentiometer (10 Ω to 10 MΩ)"),
                ),
                Some(_) => {}
            },
            (ValueRule::Ratio, Some(text)) => {
                if parse_ratio(text).is_none_or(|(p, s)| p <= 0.0 || s <= 0.0) {
                    self.report(
                        at,
                        format!(
                            "\"{text}\" is not a transformer's value; write its primary and \
                             secondary impedance, such as 3.4k:8, and after them what is known of it, \
                             each once: its primary inductance, its windings' resistances, its \
                             couplings (over 0, at most 1): 3.4k:8 40H rp=90 rs=0.4 k=0.9995 kh=0.9997; and where its core saturates, in \
                             volt-seconds across the whole primary: sat=0.8"
                        ),
                    );
                }
            }
        }
    }

    fn nets(&mut self) {
        let circuit = self.circuit;
        // What is on each net: pins as `R1.2`, ports as `port in`.
        let mut on: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for component in &circuit.components {
            for (pin, net) in &component.pins {
                if let Some(net) = net {
                    on.entry(net)
                        .or_default()
                        .push(format!("{}.{pin}", component.reference));
                }
            }
        }
        for port in &circuit.ports {
            on.entry(&port.net)
                .or_default()
                .push(format!("port {}", port.name));
        }

        let mut seen = BTreeSet::new();
        let mut grounds = Vec::new();
        for net in &circuit.nets {
            let name = net.name.as_str();
            let at = format!("nets.{name}");
            if !is_name(name) {
                self.report(
                    &at,
                    format!("\"{name}\" is not a name for a net; use letters, digits and _ - + ."),
                );
                continue;
            }
            if !seen.insert(name) {
                self.report(&at, format!("there are two nets called {name}"));
                continue;
            }
            if !NET_CLASSES.contains(&net.class.as_str()) {
                self.report(
                    format!("{at}.class"),
                    format!(
                        "\"{}\" is not a class of net; use signal, supply or ground",
                        net.class
                    ),
                );
            }
            if net.class == "ground" {
                grounds.push(name);
            }
            // The ground may wait for its first component.
            if !on.contains_key(name) && net.class != "ground" {
                self.report(&at, "nothing is connected to it");
            }
            for (index, wire) in net.wires.iter().enumerate() {
                let [x1, y1, x2, y2] = wire;
                if (x1, y1) == (x2, y2) {
                    self.report(
                        format!("{at}.wires[{index}]"),
                        format!("a wire from ({x1}, {y1}) to itself"),
                    );
                }
                if !is_near(wire) {
                    self.report(format!("{at}.wires[{index}]"), far(wire));
                }
            }
            for (index, flag) in net.flags.iter().enumerate() {
                if !is_rotation(flag.rot) {
                    self.report(
                        format!("{at}.flags[{index}].rot"),
                        format!("{} is not a rotation; use 0, 90, 180 or 270", flag.rot),
                    );
                }
                if !is_near(&flag.at) {
                    self.report(format!("{at}.flags[{index}].at"), far(&flag.at));
                }
            }
        }
        for (name, pins) in &on {
            // The other side of every port is the ground: a source, a
            // load and a supply all return to it, so one pin there is
            // joined to them, as in a circuit of one part.
            if grounds.contains(name) && !circuit.ports.is_empty() {
                continue;
            }
            if let [only] = pins.as_slice() {
                self.report(
                    format!("nets.{name}"),
                    format!("only {only} is on it; a net joins at least two pins"),
                );
            }
        }
        match grounds.as_slice() {
            [] if !circuit.components.is_empty() => self.report(
                "nets",
                "there is no ground; give one net the class \"ground\", since every voltage \
                 is measured from it",
            ),
            [] | [_] => {}
            several => self.report(
                "nets",
                format!(
                    "{} {} have the class \"ground\"; one net is the ground, and every \
                     voltage is measured from it",
                    listed(several),
                    if several.len() == 2 { "both" } else { "all" }
                ),
            ),
        }
    }

    fn controls(&mut self) {
        let circuit = self.circuit;
        // Each device that has a setting, by its first section's kind.
        let mut devices: BTreeMap<&str, (&Kind, ControlKind)> = BTreeMap::new();
        for component in &circuit.components {
            if let Some((device, _)) = split_reference(&component.reference)
                && let Some(kind) = kind_named(&component.kind)
                && let Some(control) = kind.control
            {
                devices.entry(device).or_insert((kind, control));
            }
        }
        let mut seen = BTreeSet::new();
        for control in &circuit.controls {
            let device = control.reference.as_str();
            let at = format!("controls.{device}");
            if !seen.insert(device) {
                self.report(&at, format!("there are two controls for {device}"));
                continue;
            }
            self.text(format!("{at}.name"), &control.name, false);
            let Some((kind, wanted)) = devices.get(device) else {
                self.report(
                    &at,
                    format!("there is no potentiometer, trimmer or switch called {device}"),
                );
                continue;
            };
            let name = kind
                .phrase
                .split_once(' ')
                .map_or(kind.phrase, |(_, name)| name);
            match (wanted, &control.setting) {
                (ControlKind::Rotation, Setting::Rotation(turn)) => {
                    if !(0.0..=1.0).contains(turn) {
                        self.report(
                            format!("{at}.setting"),
                            format!(
                                "{turn} is out of range; {} {name} turns from 0 to 1",
                                article(name)
                            ),
                        );
                    }
                }
                (ControlKind::Rotation, Setting::Position(position)) => self.report(
                    format!("{at}.setting"),
                    format!(
                        "\"{position}\" is not a setting for {} {name}; write a number from \
                         0 to 1",
                        article(name)
                    ),
                ),
                (ControlKind::Positions(positions), setting) => {
                    let position = match setting {
                        Setting::Position(position) => position.clone(),
                        Setting::Rotation(turn) => turn.to_string(),
                    };
                    let known = matches!(setting, Setting::Position(_))
                        && positions.contains(&position.as_str());
                    if !known {
                        let quoted: Vec<String> =
                            positions.iter().map(|p| format!("\"{p}\"")).collect();
                        self.report(
                            format!("{at}.setting"),
                            format!(
                                "{setting} is not a position of {} {name}; use {}",
                                article(name),
                                quoted.join(" or ")
                            ),
                        );
                    }
                }
            }
        }
        for (device, (kind, _)) in &devices {
            if !seen.contains(device) {
                let example = match kind.control {
                    Some(ControlKind::Positions(positions)) => format!("\"{}\"", positions[0]),
                    _ => "0.5".to_owned(),
                };
                self.report(
                    "controls",
                    format!(
                        "{device} has no setting; add {{\"ref\": \"{device}\", \"name\": \"…\", \
                         \"setting\": {example}}}"
                    ),
                );
            }
        }
    }

    fn termination(&mut self, at: &str, termination: &Termination, kinds: &[&str], what: &str) {
        if !kinds.contains(&termination.kind.as_str()) {
            let quoted: Vec<&str> = kinds.to_vec();
            self.report(
                format!("{at}.kind"),
                format!(
                    "\"{}\" is not a kind of {what}; use {}",
                    termination.kind,
                    listed(&quoted).replace(" and ", " or ")
                ),
            );
        }
        // What each may be: a resistance as a resistor's, and an
        // inductance or a capacitance none or as much as a component's.
        let parts = [
            (
                "resistance",
                &termination.resistance,
                Unit::Ohm,
                1e-3,
                1e11,
                "1 mΩ to 100 GΩ",
            ),
            (
                "inductance",
                &termination.inductance,
                Unit::Henry,
                0.0,
                1e4,
                "at most 10 kH",
            ),
            (
                "capacitance",
                &termination.capacitance,
                Unit::Farad,
                0.0,
                10.0,
                "at most 10 F",
            ),
        ];
        for (field, text, unit, least, most, range) in parts {
            let Some(text) = text else { continue };
            let Some(value) = self.quantity(&format!("{at}.{field}"), text, unit) else {
                continue;
            };
            if value < 0.0 {
                self.report(format!("{at}.{field}"), format!("{text} is negative"));
            } else if !(least..=most).contains(&value) {
                self.report(
                    format!("{at}.{field}"),
                    format!("{text} is out of range for a {what}'s {field} ({range})"),
                );
            }
        }
        // Only a speaker resonates, and says where and how sharply.
        for (field, text) in [("resonance", &termination.resonance), ("q", &termination.q)] {
            let Some(text) = text else { continue };
            if termination.kind != "speaker" {
                self.report(
                    format!("{at}.{field}"),
                    format!(
                        "only a speaker has one; this is a {} {what}",
                        termination.kind
                    ),
                );
                continue;
            }
            if field == "resonance" {
                let Some(hertz) = self.quantity(&format!("{at}.{field}"), text, Unit::Hertz) else {
                    continue;
                };
                if !(1.0..=20e3).contains(&hertz) {
                    self.report(
                        format!("{at}.{field}"),
                        format!(
                            "{text} is out of range for a speaker's resonance (1 Hz to 20 kHz)"
                        ),
                    );
                }
            } else if !text
                .parse::<f64>()
                .is_ok_and(|q| (0.1..=100.0).contains(&q))
            {
                self.report(
                    format!("{at}.{field}"),
                    format!("\"{text}\" is not a resonance's Q: a number from 0.1 to 100"),
                );
            }
        }
        // And only a speaker is a part of the catalogue.
        if let Some(part) = &termination.part {
            if termination.kind != "speaker" {
                self.report(
                    format!("{at}.part"),
                    format!(
                        "only a speaker is a part of the catalogue; this is a {} {what}",
                        termination.kind
                    ),
                );
            } else if part.trim().is_empty() {
                self.report(
                    format!("{at}.part"),
                    "empty; write the id of a speaker's record, or leave it out".to_owned(),
                );
            }
        }
        if termination.kind != "ideal" && termination.resistance.is_none() {
            self.report(
                format!("{at}.resistance"),
                format!(
                    "missing; a {} {what} needs its resistance",
                    termination.kind
                ),
            );
        }
        if termination.kind == "pickup" && termination.inductance.is_none() {
            self.report(
                format!("{at}.inductance"),
                "missing; a pickup is a resistance and an inductance in series, and needs both",
            );
        }
    }

    fn ports(&mut self) {
        let circuit = self.circuit;
        let mut seen = BTreeSet::new();
        for port in &circuit.ports {
            let name = port.name.as_str();
            let at = format!("ports.{name}");
            if !is_name(name) {
                self.report(
                    &at,
                    format!("\"{name}\" is not a name for a port; use letters, digits and _ - + ."),
                );
                continue;
            }
            if !seen.insert(name) {
                self.report(&at, format!("there are two ports called {name}"));
                continue;
            }
            if !is_name(&port.net) {
                self.report(
                    format!("{at}.net"),
                    format!(
                        "\"{}\" is not a name for a net; use letters, digits and _ - + .",
                        port.net
                    ),
                );
            }
            if !is_rotation(port.rot) {
                self.report(
                    format!("{at}.rot"),
                    format!("{} is not a rotation; use 0, 90, 180 or 270", port.rot),
                );
            }
            if let Some(place) = port.at.filter(|place| !is_near(place)) {
                self.report(format!("{at}.at"), far(&place));
            }
            // Which of its fields each kind of port has.
            let (source, load, voltage) = match port.kind.as_str() {
                "input" => (true, false, false),
                "output" => (false, true, false),
                "supply" => (false, false, true),
                other => {
                    self.report(
                        format!("{at}.kind"),
                        format!(
                            "\"{other}\" is not a kind of port; use {}",
                            listed(&PORT_KINDS).replace(" and ", " or ")
                        ),
                    );
                    continue;
                }
            };
            let article = if port.kind == "supply" { "a" } else { "an" };
            let fields = [
                ("source", port.source.is_some(), source, "what drives it"),
                ("load", port.load.is_some(), load, "what it drives"),
                ("voltage", port.voltage.is_some(), voltage, "its voltage"),
                ("resistance", port.resistance.is_some(), voltage, ""),
                ("level", port.level.is_some(), source, ""),
            ];
            for (field, there, belongs, what) in fields {
                if there && !belongs {
                    self.report(
                        format!("{at}.{field}"),
                        format!("{article} {} port has no {field}", port.kind),
                    );
                } else if !there && belongs && !what.is_empty() {
                    self.report(
                        format!("{at}.{field}"),
                        format!("missing; {article} {} port needs {what}", port.kind),
                    );
                }
            }
            if let (true, Some(termination)) = (source, &port.source) {
                self.termination(
                    &format!("{at}.source"),
                    termination,
                    &SOURCE_KINDS,
                    "source",
                );
            }
            if let (true, Some(termination)) = (load, &port.load) {
                self.termination(&format!("{at}.load"), termination, &LOAD_KINDS, "load");
            }
            if let (true, Some(text)) = (voltage, &port.voltage)
                && let Some(volts) = self.quantity(&format!("{at}.voltage"), text, Unit::Volt)
                && !(-1e4..=1e4).contains(&volts)
            {
                self.report(
                    format!("{at}.voltage"),
                    format!("{text} is out of range for a supply's voltage (-10 kV to 10 kV)"),
                );
            }
            // The largest an input's source gives, as a peak: more than
            // nothing, and no more than a supply's voltage may be.
            if let (true, Some(text)) = (source, &port.level)
                && let Some(volts) = self.quantity(&format!("{at}.level"), text, Unit::Volt)
                && !(volts > 0.0 && volts <= 1e4)
            {
                self.report(
                    format!("{at}.level"),
                    format!(
                        "{text} is out of range for the largest an input's source gives, as a \
                         peak voltage (more than 0, at most 10 kV)"
                    ),
                );
            }
            // No resistance is said by leaving it out, or by 0.
            if let (true, Some(text)) = (voltage, &port.resistance)
                && let Some(ohms) = self.quantity(&format!("{at}.resistance"), text, Unit::Ohm)
            {
                if ohms < 0.0 {
                    self.report(format!("{at}.resistance"), format!("{text} is negative"));
                } else if ohms > 1e11 {
                    self.report(
                        format!("{at}.resistance"),
                        format!(
                            "{text} is out of range for a supply's resistance (at most 100 GΩ)"
                        ),
                    );
                }
            }
        }
    }

    fn probes(&mut self) {
        let circuit = self.circuit;
        let nets: BTreeSet<String> = circuit.used_nets().into_iter().collect();
        let mut seen = BTreeSet::new();
        for probe in &circuit.probes {
            let name = probe.name.as_str();
            let at = format!("probes.{name}");
            if !is_name(name) {
                self.report(
                    &at,
                    format!(
                        "\"{name}\" is not a name for a probe; use letters, digits and _ - + ."
                    ),
                );
                continue;
            }
            if !seen.insert(name) {
                self.report(&at, format!("there are two probes called {name}"));
                continue;
            }
            if let Some(place) = probe.at.filter(|place| !is_near(place)) {
                self.report(format!("{at}.at"), far(&place));
            }
            match (&probe.net, &probe.through) {
                (Some(_), Some(_)) | (None, None) => self.report(
                    &at,
                    "a probe measures either the voltage of a net (\"net\") or the current \
                     through a component (\"through\"): one of the two",
                ),
                (Some(net), None) => {
                    for (field, net) in [("net", Some(net)), ("minus", probe.minus.as_ref())] {
                        if let Some(net) = net
                            && !nets.contains(net)
                        {
                            self.report(
                                format!("{at}.{field}"),
                                format!("there is no net \"{net}\""),
                            );
                        }
                    }
                }
                (None, Some(reference)) => {
                    let component = circuit
                        .components
                        .iter()
                        .find(|component| &component.reference == reference);
                    match component.map(|component| kind_named(&component.kind)) {
                        None => self.report(
                            format!("{at}.through"),
                            format!("there is no component {reference}"),
                        ),
                        Some(Some(kind)) if kind.pins.len() != 2 => self.report(
                            format!("{at}.through"),
                            format!(
                                "{reference} is {}; the current through a component is \
                                 measured on one with two pins",
                                kind.phrase
                            ),
                        ),
                        Some(_) => {}
                    }
                    if probe.minus.is_some() {
                        self.report(
                            format!("{at}.minus"),
                            "a probe of a current has no second net",
                        );
                    }
                }
            }
        }
    }

    fn stages(&mut self) {
        let mut seen = BTreeSet::new();
        for stage in &self.circuit.stages {
            let id = stage.id.as_str();
            self.text(format!("stages.{id}.name"), &stage.name, false);
            if !is_name(id) {
                self.report(
                    format!("stages.{id}"),
                    format!("\"{id}\" is not an id for a stage; use letters, digits and _ - + ."),
                );
            } else if !seen.insert(id) {
                self.report(
                    format!("stages.{id}"),
                    format!("there are two stages with the id {id}"),
                );
            }
        }
    }
}

/// `a` or `an`, for the noun that follows.
fn article(noun: &str) -> &'static str {
    let first = noun.chars().next().unwrap_or(' ').to_ascii_lowercase();
    // "an SPST switch", "an NPN transistor", "an LED": spelt out, a vowel sound.
    let spelt = noun.split(' ').next().is_some_and(|word| {
        word.len() > 1 && word.chars().all(|c| c.is_ascii_uppercase() || c == '-')
    });
    let vowel = if spelt {
        matches!(
            first,
            'a' | 'e' | 'f' | 'h' | 'i' | 'l' | 'm' | 'n' | 'o' | 'r' | 's' | 'x'
        )
    } else {
        matches!(first, 'a' | 'e' | 'i' | 'o')
    };
    if vowel { "an" } else { "a" }
}

impl Circuit {
    /// Everything wrong with the circuit, in the order of the file. An
    /// empty list means it can be drawn and simulated.
    pub fn problems(&self) -> Vec<Problem> {
        let mut check = Check {
            circuit: self,
            problems: Vec::new(),
        };
        if self.format != FORMAT {
            check.report(
                "format",
                format!("{} is not a format this build reads", self.format),
            );
        }
        check.text("name", &self.name, false);
        check.text("description", &self.description, true);
        if let Some(origin) = &self.origin {
            check.text("origin.source", &origin.source, false);
            check.text("origin.checked", &origin.checked, false);
            if origin.source.trim().is_empty() {
                check.report(
                    "origin.source",
                    "is empty; say where the circuit came from: an address, or a title and its \
                     author",
                );
            }
            if !super::ORIGINS.contains(&origin.how.as_str()) {
                check.report(
                    "origin.how",
                    format!(
                        "`{}` is not a way a circuit comes here; it is {}",
                        origin.how,
                        super::ORIGINS.join(" or ")
                    ),
                );
            }
        }
        check.stages();
        check.components();
        check.nets();
        check.controls();
        check.ports();
        check.probes();
        check.single();
        // A message is a line that can be shown, whatever the file holds.
        for problem in &mut check.problems {
            problem.at = shown(&problem.at);
            problem.message = shown(&problem.message);
        }
        check.problems
    }
}

impl Check<'_> {
    /// The single sheet's places: each of something the circuit has,
    /// once, and turned a way a thing can be.
    fn single(&mut self) {
        let circuit = self.circuit;
        let Some(places) = &circuit.single else {
            return;
        };
        let mut seen: Vec<String> = Vec::new();
        let mut once = |check: &mut Self, at: String| {
            if seen.contains(&at) {
                check.report(at.clone(), "is placed twice on the single sheet");
            }
            seen.push(at);
        };
        for placed in &places.components {
            let at = format!("single.{}", placed.reference);
            if !circuit
                .components
                .iter()
                .any(|component| component.reference == placed.reference)
            {
                self.report(at.clone(), "there is no such component to place");
            }
            if !is_rotation(placed.rot) {
                self.report(
                    format!("{at}.rot"),
                    format!("{} is not a rotation; use 0, 90, 180 or 270", placed.rot),
                );
            }
            if !is_near(&placed.at) {
                self.report(format!("{at}.at"), far(&placed.at));
            }
            once(self, at);
        }
        for drawn in &places.nets {
            let at = format!("single.nets.{}", drawn.name);
            if !circuit.nets.iter().any(|net| net.name == drawn.name) {
                self.report(at.clone(), "there is no such net to draw");
            }
            for (index, wire) in drawn.wires.iter().enumerate() {
                if !is_near(wire) {
                    self.report(format!("{at}.wires[{index}]"), far(wire));
                }
            }
            for (index, flag) in drawn.flags.iter().enumerate() {
                if !is_rotation(flag.rot) {
                    self.report(
                        format!("{at}.flags[{index}].rot"),
                        format!("{} is not a rotation; use 0, 90, 180 or 270", flag.rot),
                    );
                }
                if !is_near(&flag.at) {
                    self.report(format!("{at}.flags[{index}].at"), far(&flag.at));
                }
            }
            once(self, at);
        }
        for put in &places.ports {
            let at = format!("single.ports.{}", put.name);
            if !circuit.ports.iter().any(|port| port.name == put.name) {
                self.report(at.clone(), "there is no such port to place");
            }
            if !is_rotation(put.rot) {
                self.report(
                    format!("{at}.rot"),
                    format!("{} is not a rotation; use 0, 90, 180 or 270", put.rot),
                );
            }
            if !is_near(&put.at) {
                self.report(format!("{at}.at"), far(&put.at));
            }
            once(self, at);
        }
        for put in &places.probes {
            let at = format!("single.probes.{}", put.name);
            if !circuit.probes.iter().any(|probe| probe.name == put.name) {
                self.report(at.clone(), "there is no such probe to place");
            }
            if put.rot != 0 {
                self.report(format!("{at}.rot"), "a probe is not turned");
            }
            if !is_near(&put.at) {
                self.report(format!("{at}.at"), far(&put.at));
            }
            once(self, at);
        }
    }
}
