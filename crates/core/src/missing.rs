//! The figures a run models that nobody has stated.
//!
//! A netlist takes a component's own figures where its value or the
//! record of its part states them, and something else where neither
//! does: nothing at all (a capacitor with no series resistance), a
//! figure of ours (a tenth of a logarithmic track at half a turn), or
//! the figures of the class its model stands for. This says, for a
//! circuit, which figures those are and what is run in their place, by
//! part, so that somebody can read them from the part's sheet and state
//! them. Nothing here reads or writes.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use crate::circuit::{Circuit, Taper, parse_pot_made, parse_transformer};
use crate::netlist::{COUPLING, POT_END, PRIMARY_LOSS, SECONDARY_LOSS, TRANSFORMER_CORNER};
use crate::parts::{Part, SPEAKER, key};

/// A figure nobody states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Figure {
    /// What it is, in words.
    pub what: String,
    /// The parameters of a part's record that state it: any one group.
    pub params: Vec<Vec<&'static str>>,
    /// What is run in its place, and whose that is.
    pub instead: String,
}

/// The components of one part, or one component that names none, and
/// what is not stated of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Lacking {
    /// The part, or nothing for a component that names none.
    pub part: Option<String>,
    /// Whether the catalogue has a record of that part.
    pub known: bool,
    pub kind: String,
    /// The components, or `the load of NAME` for a speaker.
    pub of: Vec<String>,
    pub figures: Vec<Figure>,
}

/// What a circuit's run models and nobody states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct Missing {
    pub lacking: Vec<Lacking>,
    /// How many components, and speaker loads, have every modelled
    /// figure stated.
    pub complete: usize,
}

fn figure(what: &str, params: &[&[&'static str]], instead: String) -> Figure {
    Figure {
        what: what.to_owned(),
        params: params.iter().map(|group| group.to_vec()).collect(),
        instead,
    }
}

/// Whether a record states a figure: every parameter of one group, as
/// a number.
fn states(part: Option<&Part>, figure: &Figure) -> bool {
    part.is_some_and(|part| {
        figure
            .params
            .iter()
            .any(|group| group.iter().all(|name| part.number(name).is_some()))
    })
}

/// The figures a run models for a component of this kind and value,
/// less the ones its value states itself.
fn modelled(kind: &str, value: Option<&str>, model: Option<&str>) -> Vec<Figure> {
    let class = || match model {
        Some(model) => format!("its model {model}'s, which is a class's and no one part's"),
        None => "its kind's usual model's, which is a class's and no one part's".to_owned(),
    };
    match kind {
        "capacitor" | "capacitor_polarized" => vec![
            figure(
                "its series resistance (ESR)",
                &[&["esr"]],
                "nothing in its place: no series resistance".to_owned(),
            ),
            figure(
                "its leakage",
                &[&["insulation"], &["leakage", "voltage"]],
                "nothing in its place: nothing leaks across it".to_owned(),
            ),
        ],
        "inductor" => vec![figure(
            "its winding's resistance",
            &[&["dcr"]],
            "nothing in its place: a winding of no resistance".to_owned(),
        )],
        "potentiometer" | "trimmer" => {
            let Some(pot) = value.and_then(parse_pot_made) else {
                return Vec::new();
            };
            let mut figures = Vec::new();
            if pot.mid.is_none() {
                let (share, word) = match pot.taper {
                    Taper::Linear => (50, "lin"),
                    Taper::Logarithmic => (10, "log"),
                    Taper::ReverseLogarithmic => (90, "revlog"),
                };
                figures.push(figure(
                    "how much of its track is under the wiper at half a turn",
                    &[&["taper_mid"], &["taper_mid_min", "taper_mid_max"]],
                    format!("ours: {share} %, by its taper's word `{word}`"),
                ));
            }
            if pot.end.is_none() {
                figures.push(figure(
                    "what is left at an end of its track",
                    &[&["end_resistance"]],
                    format!("ours: {POT_END} Ω"),
                ));
            }
            figures
        }
        "transformer" => {
            let Some(read) = value.and_then(parse_transformer) else {
                return Vec::new();
            };
            let mut figures = Vec::new();
            if read.henries.is_none() {
                figures.push(figure(
                    "its primary's inductance",
                    &[&["primary_inductance"]],
                    format!(
                        "ours: what puts its low corner at {TRANSFORMER_CORNER} Hz into its \
                         primary's impedance"
                    ),
                ));
            }
            if read.primary_ohms.is_none() {
                figures.push(figure(
                    "its primary winding's resistance",
                    &[&["primary_dcr"]],
                    format!(
                        "ours: {} % of its primary's impedance",
                        PRIMARY_LOSS * 100.0
                    ),
                ));
            }
            if read.secondary_ohms.is_none() {
                figures.push(figure(
                    "its secondary winding's resistance",
                    &[&["secondary_dcr"]],
                    format!(
                        "ours: {} % of its secondary's impedance",
                        SECONDARY_LOSS * 100.0
                    ),
                ));
            }
            if read.coupling.is_none() {
                figures.push(figure(
                    "its leakage inductance",
                    &[&["leakage_inductance"]],
                    format!("ours: a coupling of {COUPLING} between its sides"),
                ));
            }
            if read.knee.is_none() {
                figures.push(figure(
                    "where its core saturates",
                    &[&["saturation_flux"], &["rated_power", "rated_frequency"]],
                    "nothing in its place: a core that never saturates".to_owned(),
                ));
            }
            figures
        }
        "npn" | "pnp" => vec![figure(
            "the range of its current gain",
            &[&["gain_min", "gain_max"]],
            format!("{}; a spread does not draw it", class()),
        )],
        "jfet_n" | "jfet_p" => vec![
            figure(
                "the range of its saturation current",
                &[&["idss_min", "idss_max"]],
                format!("{}; a spread does not draw it", class()),
            ),
            figure(
                "the range of its cut-off voltage",
                &[&["vgs_off_min", "vgs_off_max"]],
                format!("{}; a spread does not draw it", class()),
            ),
        ],
        _ => Vec::new(),
    }
}

/// The same for a speaker load, less what the load says of itself.
fn speaker(load: &crate::circuit::Termination) -> Vec<Figure> {
    let usual = "ours: the usual speaker's, a twelve-inch guitar loudspeaker's scaled to this \
                 impedance";
    let mut figures = vec![figure(
        "its voice coil's resistance",
        &[&["re"]],
        usual.to_owned(),
    )];
    if load.inductance.is_none() {
        figures.push(figure(
            "its voice coil's inductance",
            &[&["le"]],
            usual.to_owned(),
        ));
    }
    if load.resonance.is_none() {
        figures.push(figure(
            "where its cone resonates",
            &[&["fs"]],
            usual.to_owned(),
        ));
    }
    if load.q.is_none() {
        figures.push(figure(
            "how sharp that resonance is",
            &[&["qms"]],
            usual.to_owned(),
        ));
    }
    figures.push(figure(
        "how far its impedance rises at the resonance",
        &[&["re", "qms", "qes"]],
        usual.to_owned(),
    ));
    figures
}

/// What a run of this circuit models that neither a component's value
/// nor the record of its part states, by part and then by component,
/// in the circuit's order.
pub fn missing(circuit: &Circuit, catalogue: &[Part]) -> Missing {
    let record = |id: &str| catalogue.iter().find(|part| key(&part.id) == key(id));
    let mut found = Missing::default();
    // By part and kind, in the order they first come.
    let mut order: Vec<(Option<String>, String)> = Vec::new();
    let mut by: BTreeMap<(Option<String>, String), Lacking> = BTreeMap::new();
    let mut take =
        |part: Option<&str>, kind: &str, of: String, wanted: Vec<Figure>, whose: &str| {
            if wanted.is_empty() {
                return None;
            }
            let known = part.and_then(record).filter(|part| part.kind == whose);
            let figures: Vec<Figure> = wanted
                .into_iter()
                .filter(|figure| !states(known, figure))
                .collect();
            if figures.is_empty() {
                return Some(true);
            }
            // A component with no part stands by itself; the components of
            // one part lack the same, unless their values say otherwise.
            let at = match part {
                Some(part) => (Some(key(part)), format!("{kind} {figures:?}")),
                None => (None, of.clone()),
            };
            let entry = by.entry(at.clone()).or_insert_with(|| {
                order.push(at);
                Lacking {
                    part: part.map(str::to_owned),
                    known: known.is_some(),
                    kind: kind.to_owned(),
                    of: Vec::new(),
                    figures,
                }
            });
            entry.of.push(of);
            Some(false)
        };
    for component in &circuit.components {
        let wanted = modelled(
            &component.kind,
            component.value.as_deref(),
            component.model.as_deref(),
        );
        if let Some(true) = take(
            component.part.as_deref(),
            &component.kind,
            component.reference.clone(),
            wanted,
            &component.kind,
        ) {
            found.complete += 1;
        }
    }
    for port in &circuit.ports {
        let Some(load) = port.load.as_ref().filter(|load| load.kind == "speaker") else {
            continue;
        };
        if let Some(true) = take(
            load.part.as_deref(),
            SPEAKER,
            format!("the load of {}", port.name),
            speaker(load),
            SPEAKER,
        ) {
            found.complete += 1;
        }
    }
    found.lacking = order.iter().filter_map(|at| by.remove(at)).collect();
    found
}

impl Missing {
    /// In lines, as a command prints it.
    pub fn text(&self, project: &str) -> String {
        let mut text = String::new();
        if self.lacking.is_empty() {
            let _ = writeln!(
                text,
                "{project}: nothing a run models is left unstated ({} components and loads have \
                 every such figure from their value or their part's record)",
                self.complete
            );
            return text;
        }
        let of: usize = self.lacking.iter().map(|one| one.of.len()).sum();
        let _ = writeln!(
            text,
            "{project}: {of} components and loads are run with figures that are not their own; \
             {} have every modelled figure stated",
            self.complete
        );
        for one in &self.lacking {
            let of = one.of.join(", ");
            let _ = match (&one.part, one.known) {
                (Some(part), true) => writeln!(text, "{part} ({of}), {}:", one.kind),
                (Some(part), false) => writeln!(
                    text,
                    "{part} ({of}), {}: the catalogue has no such record of this kind",
                    one.kind
                ),
                (None, _) => writeln!(text, "{of}, {}: names no part", one.kind),
            };
            for figure in &one.figures {
                let params: Vec<String> = figure
                    .params
                    .iter()
                    .map(|group| {
                        group
                            .iter()
                            .map(|name| format!("`{name}`"))
                            .collect::<Vec<_>>()
                            .join(" with ")
                    })
                    .collect();
                let _ = writeln!(
                    text,
                    "  {} ({}): not stated; run with {}",
                    figure.what,
                    params.join(", or "),
                    figure.instead
                );
            }
        }
        text.push_str(
            "State a figure read from the part's sheet in its record, with where it was read \
             and the day: `daudio parts edit ID --param NAME=VALUE --source \"ADDRESS, DAY\"`; \
             a component that names no part gets one with `daudio circuit set REF part ID`. A \
             figure nobody read is left out, not guessed.\n",
        );
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(id: &str, kind: &str, params: &[(&str, &str)]) -> Part {
        Part {
            id: id.to_owned(),
            kind: kind.to_owned(),
            params: params
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            ..Part::default()
        }
    }

    #[test]
    fn what_a_run_models_and_nobody_states_is_listed_by_part() {
        let circuit = Circuit::from_json(
            r#"{"format": 1, "name": "Some", "components": [
              {"ref": "C1", "kind": "capacitor", "value": "100n", "part": "C-A", "pins": {"1": "in", "2": "b"}},
              {"ref": "C2", "kind": "capacitor", "value": "47n", "part": "c-a", "pins": {"1": "b", "2": "c"}},
              {"ref": "C3", "kind": "capacitor_polarized", "value": "10u", "part": "C-WHOLE", "pins": {"+": "c", "-": "gnd"}},
              {"ref": "R1", "kind": "resistor", "value": "10k", "pins": {"1": "b", "2": "gnd"}},
              {"ref": "Q1", "kind": "npn", "model": "QN_GP", "part": "Q-RANGED", "pins": {"c": "c", "b": "b", "e": "gnd"}},
              {"ref": "Q2", "kind": "npn", "model": "QN_GP", "pins": {"c": "c", "b": "b", "e": "gnd"}},
              {"ref": "RV1", "kind": "potentiometer", "value": "100k log end=20", "part": "P-NONE", "pins": {"1": "gnd", "2": "out", "3": "c"}},
              {"ref": "RV2", "kind": "potentiometer", "value": "100k log mid=15% end=20", "pins": {"1": "gnd", "2": "out", "3": "c"}},
              {"ref": "T1", "kind": "transformer", "value": "5k:8 20H rp=300", "part": "T-GONE", "pins": {"p1": "c", "p2": "gnd", "s1": "spk", "s2": "gnd"}}
            ], "nets": [{"name": "gnd", "class": "ground"}],
            "ports": [
              {"name": "spk", "kind": "output", "net": "spk", "load": {"kind": "speaker", "resistance": "8", "q": "4", "part": "S-PART"}}
            ]}"#,
        )
        .unwrap();
        let catalogue = [
            part("C-A", "capacitor", &[("esr", "20m")]),
            part(
                "C-WHOLE",
                "capacitor_polarized",
                &[("esr", "1.2"), ("leakage", "3u"), ("voltage", "25")],
            ),
            part(
                "Q-RANGED",
                "npn",
                &[("gain_min", "200"), ("gain_max", "450")],
            ),
            part("P-NONE", "potentiometer", &[("taper", "A")]),
            part("S-PART", SPEAKER, &[("re", "6.2"), ("fs", "80Hz")]),
        ];
        let found = missing(&circuit, &catalogue);
        // C3 and Q1 lack nothing; the resistor has nothing modelled, and
        // RV2's value says all of it.
        assert_eq!(found.complete, 2);
        let said: Vec<(Option<&str>, bool, String, Vec<&str>)> = found
            .lacking
            .iter()
            .map(|one| {
                (
                    one.part.as_deref(),
                    one.known,
                    one.of.join(" "),
                    one.figures
                        .iter()
                        .map(|figure| figure.params[0][0])
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                (Some("C-A"), true, "C1 C2".to_owned(), vec!["insulation"]),
                (None, false, "Q2".to_owned(), vec!["gain_min"]),
                // Its end is in its value.
                (Some("P-NONE"), true, "RV1".to_owned(), vec!["taper_mid"]),
                // Its inductance and its primary's resistance are too,
                // and the catalogue has no record of it.
                (
                    Some("T-GONE"),
                    false,
                    "T1".to_owned(),
                    vec!["secondary_dcr", "leakage_inductance", "saturation_flux"]
                ),
                // The load says its own Q; the peak needs `qms` and
                // `qes` of the record all the same.
                (
                    Some("S-PART"),
                    true,
                    "the load of spk".to_owned(),
                    vec!["le", "re"]
                ),
            ]
        );
        let text = found.text("some");
        assert!(
            text.starts_with(
                "some: 6 components and loads are run with figures that are not their own; 2 \
                 have every modelled figure stated\n\
                 C-A (C1, C2), capacitor:\n  \
                 its leakage (`insulation`, or `leakage` with `voltage`): not stated; run with \
                 nothing in its place: nothing leaks across it\n\
                 Q2, npn: names no part\n  \
                 the range of its current gain (`gain_min` with `gain_max`): not stated; run \
                 with its model QN_GP's, which is a class's and no one part's; a spread does \
                 not draw it\n\
                 P-NONE (RV1), potentiometer:\n  \
                 how much of its track is under the wiper at half a turn (`taper_mid`, or \
                 `taper_mid_min` with `taper_mid_max`): not stated; run with ours: 10 %, by its \
                 taper's word `log`\n\
                 T-GONE (T1), transformer: the catalogue has no such record of this kind\n"
            ),
            "{text}"
        );
        assert!(text.contains("--source \"ADDRESS, DAY\""), "{text}");
        // With every figure stated there is nothing to say but that.
        let whole = Circuit::from_json(
            r#"{"format": 1, "name": "Whole", "components": [
              {"ref": "C3", "kind": "capacitor_polarized", "value": "10u", "part": "C-WHOLE", "pins": {"+": "c", "-": "gnd"}}
            ], "nets": [{"name": "gnd", "class": "ground"}], "ports": []}"#,
        )
        .unwrap();
        assert_eq!(
            missing(&whole, &catalogue).text("whole"),
            "whole: nothing a run models is left unstated (1 components and loads have every \
             such figure from their value or their part's record)\n"
        );
    }
}
