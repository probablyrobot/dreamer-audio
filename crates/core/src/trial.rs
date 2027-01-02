//! Trying a control's position without storing it.
//!
//! A knob turned while testing is a trial position: runs are made on the
//! circuit with it and the panes show it, but the circuit's file is as
//! it was until the positions are kept. A trial is only positions of
//! controls the circuit has; what it makes of a circuit is what the
//! `control` operation would make of it, so a position is refused here
//! exactly where storing it would be. Nothing here reads or writes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::circuit::{
    Circuit, CircuitOp, ControlKind, Setting, Taper, kind_named, split_reference,
};
use crate::models::Library;
use crate::netlist::track;
use crate::results::eng;

/// Trial positions, by the control's device: `RV1`, `SW1`.
pub type Positions = BTreeMap<String, Setting>;

/// A change to the trial positions of a circuit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum TrialOp {
    /// Try a control at a position.
    Set {
        #[serde(rename = "ref")]
        reference: String,
        setting: Setting,
    },
    /// Back to the stored position: one control, or all with none named.
    Back {
        #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
        reference: Option<String>,
    },
    /// Store the trial positions in the circuit, and try nothing.
    Keep,
}

/// One control, as a pane shows it and a command says it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Knob {
    /// The device: `RV1`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// What is printed beside it: "Drive".
    pub name: String,
    /// `potentiometer`, `trimmer` or `switch`.
    pub kind: String,
    /// The position the circuit's file has.
    pub stored: Setting,
    /// The position that is used now: the trial one, or the stored.
    pub now: Setting,
    /// Whether `now` is a trial position.
    pub tried: bool,
    /// A switch's positions; none for a potentiometer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<String>,
    /// A potentiometer's taper: `lin`, `log` or `revlog`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper: Option<String>,
    /// A potentiometer's resistance from pin 1 to the wiper and from the
    /// wiper to pin 3 at `now`, in ohms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ohms: Option<[f64; 2]>,
    /// The same in words, with the position: `0.70 · 21.4 kΩ | 78.6 kΩ, log`.
    pub said: String,
}

/// The part chosen for a control's device, if one is.
fn part_of<'a>(circuit: &'a Circuit, device: &str) -> Option<&'a str> {
    circuit
        .components
        .iter()
        .filter(|component| {
            split_reference(&component.reference).is_some_and(|(of, _)| of == device)
        })
        .find_map(|component| component.part.as_deref())
}

fn kind_of(circuit: &Circuit, device: &str) -> Option<(&'static str, ControlKind, String)> {
    circuit
        .components
        .iter()
        .filter(|component| {
            split_reference(&component.reference).is_some_and(|(of, _)| of == device)
        })
        .find_map(|component| {
            let kind = kind_named(&component.kind)?;
            Some((
                kind.name,
                kind.control?,
                component.value.clone().unwrap_or_default(),
            ))
        })
}

/// The trial positions that still mean something for this circuit: a
/// control that is gone, or a position the control no longer has, is
/// left out, and so is one that is the stored position.
pub fn held(circuit: &Circuit, trial: &Positions) -> Positions {
    trial
        .iter()
        .filter(|(reference, setting)| {
            let stored = circuit
                .controls
                .iter()
                .find(|control| &control.reference == *reference);
            stored.is_some_and(|control| &control.setting != *setting)
                && circuit
                    .changed_by(&[CircuitOp::Control {
                        reference: (*reference).clone(),
                        name: None,
                        setting: Some((*setting).clone()),
                    }])
                    .is_ok()
        })
        .map(|(reference, setting)| (reference.clone(), setting.clone()))
        .collect()
}

/// The operations that store these positions.
pub fn keeping(circuit: &Circuit, trial: &Positions) -> Vec<CircuitOp> {
    held(circuit, trial)
        .into_iter()
        .map(|(reference, setting)| CircuitOp::Control {
            reference,
            name: None,
            setting: Some(setting),
        })
        .collect()
}

/// The circuit as it is tried: with the trial positions in place of the
/// stored ones. The circuit itself when nothing is tried.
pub fn tried(circuit: &Circuit, trial: &Positions) -> Circuit {
    let ops = keeping(circuit, trial);
    if ops.is_empty() {
        return circuit.clone();
    }
    circuit
        .changed_by(&ops)
        .map_or_else(|_| circuit.clone(), |(changed, _)| changed)
}

/// The trial positions after a change, or why not. `Keep` is not a
/// change to them: whoever stores the circuit does that, and then tries
/// nothing.
pub fn changed(circuit: &Circuit, trial: &Positions, op: &TrialOp) -> Result<Positions, String> {
    let mut next = held(circuit, trial);
    match op {
        TrialOp::Set { reference, setting } => {
            if !circuit
                .controls
                .iter()
                .any(|control| &control.reference == reference)
            {
                return Err(match kind_of(circuit, reference) {
                    Some(_) => format!(
                        "{reference} is not a control of the circuit yet: `daudio circuit \
                         control {reference}` makes it one"
                    ),
                    None => {
                        format!("there is no potentiometer, trimmer or switch called {reference}")
                    }
                });
            }
            circuit
                .changed_by(&[CircuitOp::Control {
                    reference: reference.clone(),
                    name: None,
                    setting: Some(setting.clone()),
                }])
                .map_err(|error| error.message)?;
            next.insert(reference.clone(), setting.clone());
        }
        TrialOp::Back {
            reference: Some(reference),
        } => {
            if !circuit
                .controls
                .iter()
                .any(|control| &control.reference == reference)
            {
                return Err(format!("{reference} is not a control of the circuit"));
            }
            next.remove(reference);
        }
        TrialOp::Back { reference: None } | TrialOp::Keep => next.clear(),
    }
    Ok(held(circuit, &next))
}

/// Every control of the circuit, in the circuit's order, with where it
/// stands now. A potentiometer is as its value says it is made, and no
/// part's record is asked: [`knobs_with`] asks.
pub fn knobs(circuit: &Circuit, trial: &Positions) -> Vec<Knob> {
    knobs_with(circuit, trial, &Library::default())
}

/// The same, with what the catalogue's parts state of how a
/// potentiometer is made (`library`), as a netlist of the circuit has
/// it.
pub fn knobs_with(circuit: &Circuit, trial: &Positions, library: &Library) -> Vec<Knob> {
    let trial = held(circuit, trial);
    circuit
        .controls
        .iter()
        .filter_map(|control| {
            let (kind, wanted, value) = kind_of(circuit, &control.reference)?;
            let now = trial
                .get(&control.reference)
                .unwrap_or(&control.setting)
                .clone();
            let tried = trial.contains_key(&control.reference);
            let mut knob = Knob {
                reference: control.reference.clone(),
                name: control.name.clone(),
                kind: if matches!(wanted, ControlKind::Positions(_)) {
                    "switch".to_owned()
                } else {
                    kind.to_owned()
                },
                stored: control.setting.clone(),
                now: now.clone(),
                tried,
                positions: Vec::new(),
                taper: None,
                ohms: None,
                said: String::new(),
            };
            match (wanted, &now) {
                (ControlKind::Positions(known), Setting::Position(position)) => {
                    knob.positions = known.iter().map(|&name| name.to_owned()).collect();
                    knob.said.clone_from(position);
                }
                (ControlKind::Rotation, Setting::Rotation(turn)) => {
                    knob.said = format!("{turn:.2}");
                    let part = part_of(circuit, &control.reference);
                    if let Some(track) = track(&value, part, library) {
                        let ohms = track.ohms;
                        let along = track.along(turn.clamp(0.0, 1.0));
                        let word = match track.named {
                            Taper::Linear => "lin",
                            Taper::Logarithmic => "log",
                            Taper::ReverseLogarithmic => "revlog",
                        };
                        knob.taper = Some(word.to_owned());
                        knob.ohms = Some([along * ohms, (1.0 - along) * ohms]);
                        // A track whose mid-point is stated says it:
                        // the word alone would be another curve.
                        let made = match track.mid {
                            Some((mid, _)) => format!("{word}, {:.0} % at half", mid * 100.0),
                            None => word.to_owned(),
                        };
                        knob.said = format!(
                            "{turn:.2} · {} | {}, {made}",
                            eng(along * ohms, "Ω"),
                            eng((1.0 - along) * ohms, "Ω")
                        );
                    }
                }
                _ => knob.said = now.to_string(),
            }
            Some(knob)
        })
        .collect()
}

/// The controls in lines, as a command prints them.
pub fn text(knobs: &[Knob]) -> String {
    if knobs.is_empty() {
        return "the circuit has no controls\n".to_owned();
    }
    let mut text = String::new();
    for knob in knobs {
        text.push_str(&format!(
            "{} {}: {}{}\n",
            knob.reference,
            knob.name,
            knob.said,
            if knob.tried {
                match &knob.stored {
                    Setting::Rotation(turn) => format!(" (tried; stored {turn})"),
                    Setting::Position(position) => format!(" (tried; stored {position})"),
                }
            } else {
                String::new()
            }
        ));
    }
    if knobs.iter().any(|knob| knob.tried) {
        text.push_str(
            "trial positions are used for runs and are not in circuit.json: `daudio circuit \
             controls --keep` stores them, `--back` drops them\n",
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circuit::parse_pot;

    fn overdrive() -> Circuit {
        Circuit::from_json(include_str!("../../../fixtures/circuits/overdrive.json")).unwrap()
    }

    #[test]
    fn a_trial_position_changes_what_is_run_and_not_what_is_stored() {
        let circuit = overdrive();
        let first = circuit.controls[0].clone();
        let Setting::Rotation(stored) = first.setting else {
            panic!("the overdrive's first control is a potentiometer");
        };
        let nothing = Positions::new();
        assert_eq!(tried(&circuit, &nothing), circuit);
        let knob = &knobs(&circuit, &nothing)[0];
        assert!(!knob.tried);
        assert_eq!(knob.now, knob.stored);
        let [lo, hi] = knob.ohms.unwrap();
        let (ohms, _) = parse_pot(
            &circuit
                .components
                .iter()
                .find(|part| part.reference.starts_with(&first.reference))
                .unwrap()
                .value
                .clone()
                .unwrap(),
        )
        .unwrap();
        assert!((lo + hi - ohms).abs() < 1e-6, "{lo} + {hi} is not {ohms}");

        // Tried at another place: the circuit that is run has it there,
        // and the one that is stored does not.
        let other = if stored > 0.5 { 0.1 } else { 0.9 };
        let set = TrialOp::Set {
            reference: first.reference.clone(),
            setting: Setting::Rotation(other),
        };
        let trial = changed(&circuit, &nothing, &set).unwrap();
        assert_eq!(trial.len(), 1);
        let run = tried(&circuit, &trial);
        assert_eq!(run.controls[0].setting, Setting::Rotation(other));
        assert_eq!(circuit.controls[0].setting, Setting::Rotation(stored));
        let library = crate::models::Library::generic();
        let deck = |circuit: &Circuit| {
            crate::netlist::netlist(circuit, library, crate::netlist::Options::default())
                .map(|netlist| netlist.text)
                .ok()
        };
        assert!(deck(&run).is_some());
        assert_ne!(deck(&run), deck(&circuit));
        let knob = &knobs(&circuit, &trial)[0];
        assert!(knob.tried);
        assert_eq!(knob.stored, Setting::Rotation(stored));
        assert!(
            knob.said.starts_with(&format!("{other:.2} · ")),
            "{}",
            knob.said
        );
        assert!(text(&knobs(&circuit, &trial)).contains("(tried; stored"));

        // Keeping is the control operation; back drops it; the stored
        // position tried is no trial.
        assert_eq!(
            keeping(&circuit, &trial),
            [CircuitOp::Control {
                reference: first.reference.clone(),
                name: None,
                setting: Some(Setting::Rotation(other)),
            }]
        );
        let back = changed(&circuit, &trial, &TrialOp::Back { reference: None }).unwrap();
        assert!(back.is_empty());
        let same = TrialOp::Set {
            reference: first.reference.clone(),
            setting: Setting::Rotation(stored),
        };
        assert!(changed(&circuit, &trial, &same).unwrap().is_empty());

        // What storing would refuse, trying refuses, in the same words.
        for (reference, setting, why) in [
            (
                first.reference.as_str(),
                Setting::Rotation(1.5),
                "write a number from 0 to 1",
            ),
            (
                first.reference.as_str(),
                Setting::Position("on".to_owned()),
                "is not a setting",
            ),
            ("RV99", Setting::Rotation(0.5), "there is no potentiometer"),
        ] {
            let refused = changed(
                &circuit,
                &nothing,
                &TrialOp::Set {
                    reference: reference.to_owned(),
                    setting,
                },
            )
            .unwrap_err();
            assert!(refused.contains(why), "{refused}");
        }
        // A trial of a control the circuit has no longer is dropped.
        let mut gone = trial.clone();
        gone.insert("RV99".to_owned(), Setting::Rotation(0.2));
        assert_eq!(held(&circuit, &gone), trial);
    }
}
