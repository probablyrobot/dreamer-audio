//! The kinds of component there are, and what each needs.

use super::value::Unit;

/// What a kind's `value` is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ValueRule {
    /// No value: the model says what it is.
    None,
    /// One quantity within a range, with the range as a message shows it.
    Quantity {
        unit: Unit,
        least: f64,
        most: f64,
        range: &'static str,
    },
    /// A resistance and a taper: `500k log`.
    Pot,
    /// Primary and secondary impedance: `3.4k:8`.
    Ratio,
}

/// One kind of component.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    /// As written in the file.
    pub name: &'static str,
    /// As written in a message, with its article: "a resistor".
    pub phrase: &'static str,
    /// The pins every one has, in the order they are written.
    pub pins: &'static [&'static str],
    /// Pins it may have, such as a tube's heater.
    pub optional_pins: &'static [&'static str],
    pub value: ValueRule,
    /// Whether it is simulated from a device model, which it must name.
    pub needs_model: bool,
    /// Whether it has a setting, kept in the circuit's controls.
    pub control: Option<ControlKind>,
}

/// What kind of setting a component has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    /// A rotation from 0 to 1.
    Rotation,
    /// One of these positions.
    Positions(&'static [&'static str]),
}

const fn quantity(unit: Unit, least: f64, most: f64, range: &'static str) -> ValueRule {
    ValueRule::Quantity {
        unit,
        least,
        most,
        range,
    }
}

const RESISTANCE: ValueRule = quantity(Unit::Ohm, 1e-3, 1e11, "1 mΩ to 100 GΩ");
const CAPACITANCE: ValueRule = quantity(Unit::Farad, 1e-13, 10.0, "0.1 pF to 10 F");
const INDUCTANCE: ValueRule = quantity(Unit::Henry, 1e-9, 1e4, "1 nH to 10 kH");
const VOLTAGE: ValueRule = quantity(Unit::Volt, -1e4, 1e4, "-10 kV to 10 kV");
const CURRENT: ValueRule = quantity(Unit::Ampere, -100.0, 100.0, "-100 A to 100 A");

const fn kind(
    name: &'static str,
    phrase: &'static str,
    pins: &'static [&'static str],
    value: ValueRule,
) -> Kind {
    Kind {
        name,
        phrase,
        pins,
        optional_pins: &[],
        value,
        needs_model: false,
        control: None,
    }
}

const fn device(
    name: &'static str,
    phrase: &'static str,
    pins: &'static [&'static str],
    optional_pins: &'static [&'static str],
) -> Kind {
    Kind {
        name,
        phrase,
        pins,
        optional_pins,
        value: ValueRule::None,
        needs_model: true,
        control: None,
    }
}

const fn controlled(base: Kind, control: ControlKind) -> Kind {
    Kind {
        control: Some(control),
        ..base
    }
}

const HEATER: &[&str] = &["h1", "h2"];

/// Every kind. A potentiometer's pin 2 is its wiper, and its setting is
/// the wiper's way from pin 1 (0) to pin 3 (1). A switch with several
/// poles is one section per pole: `SW1a`, `SW1b`.
pub const KINDS: [Kind; 24] = [
    kind("resistor", "a resistor", &["1", "2"], RESISTANCE),
    controlled(
        kind(
            "potentiometer",
            "a potentiometer",
            &["1", "2", "3"],
            ValueRule::Pot,
        ),
        ControlKind::Rotation,
    ),
    controlled(
        kind("trimmer", "a trimmer", &["1", "2", "3"], ValueRule::Pot),
        ControlKind::Rotation,
    ),
    kind("capacitor", "a capacitor", &["1", "2"], CAPACITANCE),
    kind(
        "capacitor_polarized",
        "a polarized capacitor",
        &["+", "-"],
        CAPACITANCE,
    ),
    kind("inductor", "an inductor", &["1", "2"], INDUCTANCE),
    Kind {
        optional_pins: &["pct", "sct"],
        ..kind(
            "transformer",
            "a transformer",
            &["p1", "p2", "s1", "s2"],
            ValueRule::Ratio,
        )
    },
    device("diode", "a diode", &["a", "k"], &[]),
    device("led", "an LED", &["a", "k"], &[]),
    device("zener", "a zener diode", &["a", "k"], &[]),
    device("npn", "an NPN transistor", &["c", "b", "e"], &[]),
    device("pnp", "a PNP transistor", &["c", "b", "e"], &[]),
    device("jfet_n", "an N-channel JFET", &["d", "g", "s"], &[]),
    device("jfet_p", "a P-channel JFET", &["d", "g", "s"], &[]),
    device("mosfet_n", "an N-channel MOSFET", &["d", "g", "s"], &[]),
    device("mosfet_p", "a P-channel MOSFET", &["d", "g", "s"], &[]),
    device("opamp", "an op-amp", &["+", "-", "out", "v+", "v-"], &[]),
    device("triode", "a triode", &["p", "g", "k"], HEATER),
    device(
        "pentode",
        "a pentode",
        &["p", "g2", "g1", "k"],
        &["g3", "h1", "h2"],
    ),
    device(
        "rectifier_tube",
        "a rectifier tube",
        &["p1", "p2", "k"],
        HEATER,
    ),
    controlled(
        kind(
            "switch_spst",
            "an SPST switch",
            &["1", "2"],
            ValueRule::None,
        ),
        ControlKind::Positions(&["off", "on"]),
    ),
    controlled(
        kind(
            "switch_spdt",
            "an SPDT switch",
            &["c", "1", "2"],
            ValueRule::None,
        ),
        ControlKind::Positions(&["1", "2"]),
    ),
    kind("voltage_source", "a voltage source", &["+", "-"], VOLTAGE),
    kind("current_source", "a current source", &["+", "-"], CURRENT),
];

/// Every kind there is.
pub fn kinds() -> impl Iterator<Item = &'static Kind> {
    KINDS.iter()
}

/// The kind with this name.
pub fn kind_named(name: &str) -> Option<&'static Kind> {
    kinds().find(|kind| kind.name == name)
}

/// The kind name closest to a misspelt one, if any is close.
pub fn closest_kind(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    kinds()
        .map(|kind| (distance(&lower, kind.name), kind.name))
        .filter(|&(distance, _)| distance <= 2)
        .min_by_key(|&(distance, _)| distance)
        .map(|(_, candidate)| candidate)
}

/// How many letters must be changed, added or dropped to turn `a` into `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + usize::from(x != *y))
                .min(above + 1)
                .min(row[j] + 1);
            diagonal = above;
        }
    }
    row[b.len()]
}

impl Kind {
    /// Whether it has a pin of this name, required or not.
    pub fn has_pin(&self, pin: &str) -> bool {
        self.pins.contains(&pin) || self.optional_pins.contains(&pin)
    }

    /// Where a pin comes when the pins are written, unknown ones last.
    pub fn pin_order(&self, pin: &str) -> usize {
        self.pins
            .iter()
            .chain(self.optional_pins)
            .position(|known| *known == pin)
            .unwrap_or(usize::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_are_distinct_and_near_misses_are_found() {
        let mut names: Vec<&str> = kinds().map(|kind| kind.name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
        assert_eq!(closest_kind("resistr"), Some("resistor"));
        assert_eq!(closest_kind("Capacitor"), Some("capacitor"));
        assert_eq!(closest_kind("opamp_dual"), None);
        assert_eq!(closest_kind("flux_capacitor"), None);
        assert_eq!(closest_kind("memristor"), None);
        assert_eq!(closest_kind("triod"), Some("triode"));
    }
}
