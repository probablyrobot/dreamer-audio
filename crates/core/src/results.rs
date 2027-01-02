//! What an operating-point run found, as far as the drawing shows it: the
//! voltage of each net, what each part carries and dissipates, and what
//! of that deserves a warning. No I/O.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::circuit::Circuit;

/// A value as an engineer writes it: `4.70 mV`, `22.0 kHz`, `0 V`.
pub fn eng(value: f64, unit: &str) -> String {
    const PREFIXES: [(f64, &str); 9] = [
        (1e9, "G"),
        (1e6, "M"),
        (1e3, "k"),
        (1.0, ""),
        (1e-3, "m"),
        (1e-6, "µ"),
        (1e-9, "n"),
        (1e-12, "p"),
        (1e-15, "f"),
    ];
    if !value.is_finite() {
        return format!("? {unit}");
    }
    let size = value.abs();
    // Less than half a hundredth of the smallest prefix would be written
    // `0.00 f`, and with a sign when a solver left a negative nothing.
    if size < 5e-18 {
        return format!("0 {unit}");
    }
    let (scale, prefix) = PREFIXES
        .iter()
        .copied()
        .find(|(scale, _)| size >= scale * 0.9995)
        .unwrap_or(PREFIXES[8]);
    let scaled = value / scale;
    let digits = if scaled.abs() < 9.995 {
        2
    } else if scaled.abs() < 99.95 {
        1
    } else {
        0
    };
    format!("{scaled:.digits$} {prefix}{unit}")
}

/// What one part does at rest.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Reading {
    /// The current through it, where it has one current to speak of: a
    /// resistor's, a transistor's collector, a tube's plate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<f64>,
    /// What it dissipates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<f64>,
}

/// A circuit at rest.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OperatingPoint {
    /// Net to its voltage.
    pub nets: BTreeMap<String, f64>,
    /// Component to what it does.
    pub components: BTreeMap<String, Reading>,
    /// Net to the least and the most it was at under signal, where a
    /// run under signal was laid over this one: a plate swings far from
    /// where it rests. A net that is not here was not watched.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub swing: BTreeMap<String, [f64; 2]>,
}

/// Something at rest that is likely a mistake.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    /// The component it is about.
    #[serde(rename = "ref")]
    pub reference: String,
    /// A sentence, starting with the reference.
    pub message: String,
}

/// A transistor whose collector is nearer its emitter than this share
/// of what its base is forward of it is saturated: both its junctions
/// conduct. It is a share of the transistor's own drive and not a
/// voltage, so that it is the same rule for silicon at 0.65 V and for
/// germanium at 0.15 V. It is ours.
pub const SATURATED: f64 = 0.5;
/// One that carries less than this is taken to be cut off. It is ours,
/// and a current, since nothing in a circuit says how little a stage is
/// meant to carry: one meant to carry less is said to be cut off and is
/// not at fault, which the warning says.
pub const CUT_OFF: f64 = 1e-6;
/// An op-amp whose inputs are further apart than this is not holding
/// them together: its output is as far as it goes. It is ours.
pub const APART: f64 = 0.02;

/// The kinds that are judged at rest.
pub const JUDGED: [&str; 3] = ["npn", "pnp", "opamp"];
/// The kinds that have a state at rest that can be a mistake and are
/// not judged: there is no rule for them yet.
pub const NOT_JUDGED: [&str; 10] = [
    "jfet_n",
    "jfet_p",
    "mosfet_n",
    "mosfet_p",
    "triode",
    "pentode",
    "rectifier_tube",
    "diode",
    "led",
    "zener",
];

/// The parts of a circuit that nothing is said of at rest, each with
/// what it is: `J1 (an N-channel JFET)`.
pub fn not_judged(circuit: &Circuit) -> Vec<String> {
    circuit
        .components
        .iter()
        .filter(|component| NOT_JUDGED.contains(&component.kind.as_str()))
        .map(|component| {
            let what = crate::circuit::kind_named(&component.kind)
                .map_or(component.kind.as_str(), |kind| kind.phrase);
            format!("{} ({what})", component.reference)
        })
        .collect()
}

/// What deserves a warning in a circuit at rest: a transistor that is
/// saturated or cut off, an op-amp whose output is at a rail.
///
/// A part over its rated voltage or power is not here yet: a part has no
/// ratings until the parts catalogue gives it some.
pub fn warnings(circuit: &Circuit, point: &OperatingPoint) -> Vec<Warning> {
    let ground = circuit
        .nets
        .iter()
        .find(|net| net.class == "ground")
        .map(|net| net.name.as_str());
    let mut found = Vec::new();
    for component in &circuit.components {
        let reference = component.reference.as_str();
        let volts = |pin: &str| -> Option<f64> {
            let net = component.pins.get(pin)?.as_deref()?;
            point
                .nets
                .get(net)
                .copied()
                .or_else(|| (Some(net) == ground).then_some(0.0))
        };
        let mut warn = |message: String| {
            found.push(Warning {
                reference: reference.to_owned(),
                message,
            });
        };
        match component.kind.as_str() {
            "npn" | "pnp" => {
                let sign = if component.kind == "npn" { 1.0 } else { -1.0 };
                let (Some(c), Some(b), Some(e)) = (volts("c"), volts("b"), volts("e")) else {
                    continue;
                };
                let (across, drive) = (sign * (c - e), sign * (b - e));
                let carries = point
                    .components
                    .get(reference)
                    .and_then(|reading| reading.current)
                    .map(f64::abs);
                // Saturated only if it carries something: one with
                // nothing across it and nothing through it is cut off.
                let on = carries.is_none_or(|carries| carries >= CUT_OFF);
                if drive > 0.0 && across < SATURATED * drive && on {
                    warn(format!(
                        "{reference} is saturated: {} from collector to emitter, under half \
                         the {} from base to emitter",
                        eng(across, "V"),
                        eng(drive, "V")
                    ));
                } else if let Some(carries) = carries.filter(|carries| *carries < CUT_OFF) {
                    warn(format!(
                        "{reference} is cut off: it carries {} with {} from base to emitter, \
                         under the {} one is taken to be cut off below, which is a limit of \
                         ours; a stage meant to carry less is not at fault",
                        eng(carries, "A"),
                        eng(drive, "V"),
                        eng(CUT_OFF, "A")
                    ));
                }
            }
            "opamp" => {
                let (Some(plus), Some(minus), Some(out)) = (volts("+"), volts("-"), volts("out"))
                else {
                    continue;
                };
                if (plus - minus).abs() <= APART {
                    continue;
                }
                let rail = match (volts("v+"), volts("v-")) {
                    (Some(high), Some(low)) => {
                        if (high - out).abs() <= (out - low).abs() {
                            format!(
                                "its positive rail ({} of {})",
                                eng(out, "V"),
                                eng(high, "V")
                            )
                        } else {
                            format!("its negative rail ({} of {})", eng(out, "V"), eng(low, "V"))
                        }
                    }
                    _ => format!("a rail ({})", eng(out, "V")),
                };
                warn(format!(
                    "{reference}'s output is at {rail}: its inputs are {} apart",
                    eng((plus - minus).abs(), "V")
                ));
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circuit(components: &str) -> Circuit {
        Circuit::from_json(&format!(
            r#"{{"format": 1, "name": "T", "components": [{components}],
                "nets": [{{"name": "gnd", "class": "ground"}}]}}"#
        ))
        .unwrap()
    }

    fn point(nets: &[(&str, f64)], currents: &[(&str, f64)]) -> OperatingPoint {
        OperatingPoint {
            nets: nets
                .iter()
                .map(|(net, v)| ((*net).to_owned(), *v))
                .collect(),
            components: currents
                .iter()
                .map(|(reference, current)| {
                    (
                        (*reference).to_owned(),
                        Reading {
                            current: Some(*current),
                            power: None,
                        },
                    )
                })
                .collect(),
            ..OperatingPoint::default()
        }
    }

    #[test]
    fn numbers_are_written_as_an_engineer_writes_them() {
        assert_eq!(eng(4.7e-3, "V"), "4.70 mV");
        assert_eq!(eng(22_000.0, "Hz"), "22.0 kHz");
        assert_eq!(eng(0.0, "V"), "0 V");
        assert_eq!(eng(-2e-18, "V"), "0 V");
        assert_eq!(eng(-463.2, "V"), "-463 V");
        assert_eq!(eng(f64::NAN, "W"), "? W");
    }

    #[test]
    fn a_transistor_that_is_saturated_or_cut_off_is_said() {
        let q = |kind: &str| {
            circuit(&format!(
                r#"{{"ref": "Q1", "kind": "{kind}", "model": "M",
                    "pins": {{"c": "c", "b": "b", "e": "gnd"}}}}"#
            ))
        };
        let said = |circuit: &Circuit, point: &OperatingPoint| -> Vec<String> {
            warnings(circuit, point)
                .into_iter()
                .map(|warning| warning.message)
                .collect()
        };
        // Working: 5 V across it, 1 mA through it.
        let working = point(&[("c", 5.0), ("b", 0.65)], &[("Q1", 1e-3)]);
        assert!(said(&q("npn"), &working).is_empty());
        let saturated = point(&[("c", 0.08), ("b", 0.7)], &[("Q1", 2e-3)]);
        assert_eq!(
            said(&q("npn"), &saturated),
            [
                "Q1 is saturated: 80.0 mV from collector to emitter, under half the 700 mV from \
                 base to emitter"
            ]
        );
        let off = point(&[("c", 9.0), ("b", 0.2)], &[("Q1", 3e-10)]);
        assert_eq!(
            said(&q("npn"), &off),
            [
                "Q1 is cut off: it carries 300 pA with 200 mV from base to emitter, under the \
                 1.00 µA one is taken to be cut off below, which is a limit of ours; a stage \
                 meant to carry less is not at fault"
            ]
        );
        // Germanium, with 150 mV from base to emitter, works with 180 mV
        // across it: its collector junction is not forward. A voltage
        // for every transistor called that saturated.
        let germanium = point(&[("c", -0.18), ("b", -0.15)], &[("Q1", -2e-4)]);
        assert!(said(&q("pnp"), &germanium).is_empty());
        // And is saturated with 50 mV across it.
        let germanium = point(&[("c", -0.05), ("b", -0.15)], &[("Q1", -2e-4)]);
        assert_eq!(said(&q("pnp"), &germanium).len(), 1);
        // One with nothing across it and nothing through it is cut off,
        // not saturated.
        let dead = point(&[("c", 0.001), ("b", 0.01)], &[("Q1", 1e-12)]);
        assert!(said(&q("npn"), &dead)[0].starts_with("Q1 is cut off"));
        // A PNP is the same upside down.
        let saturated = point(&[("c", -0.05), ("b", -0.7)], &[("Q1", -2e-3)]);
        assert_eq!(
            said(&q("pnp"), &saturated),
            [
                "Q1 is saturated: 50.0 mV from collector to emitter, under half the 700 mV from \
                 base to emitter"
            ]
        );
        assert!(
            said(
                &q("pnp"),
                &point(&[("c", -5.0), ("b", -0.65)], &[("Q1", -1e-3)])
            )
            .is_empty()
        );
        // Nothing is said of what was not measured.
        assert!(said(&q("npn"), &point(&[("c", 0.0)], &[])).is_empty());
    }

    #[test]
    fn an_op_amp_at_a_rail_is_said() {
        let circuit = circuit(
            r#"{"ref": "U1a", "kind": "opamp", "model": "M",
                "pins": {"+": "p", "-": "m", "out": "o", "v+": "vcc", "v-": "gnd"}}"#,
        );
        let said = |nets: &[(&str, f64)]| -> Vec<String> {
            warnings(&circuit, &point(nets, &[]))
                .into_iter()
                .map(|warning| warning.message)
                .collect()
        };
        assert!(said(&[("p", 4.5), ("m", 4.5001), ("o", 4.5), ("vcc", 9.0)]).is_empty());
        assert_eq!(
            said(&[("p", 4.5), ("m", 3.2), ("o", 7.7), ("vcc", 9.0)]),
            [
                "U1a's output is at its positive rail (7.70 V of 9.00 V): its inputs are 1.30 V apart"
            ]
        );
        assert_eq!(
            said(&[("p", 1.0), ("m", 3.2), ("o", 1.3), ("vcc", 9.0)]),
            ["U1a's output is at its negative rail (1.30 V of 0 V): its inputs are 2.20 V apart"]
        );
    }
}
