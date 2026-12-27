//! The live engine against ngspice on the same circuits, at five
//! positions of each of their knobs (`docs/live.md`).
//!
//! The circuits of `fixtures/live/` are ours. ngspice is given the
//! netlist with the parts' full models; the live model is compiled from
//! the same netlist. What is compared is what each does to a sine from
//! 20 Hz to 20 kHz: the largest difference, in decibels, is the error
//! that is stated.

use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_server::live;
use daudio_server::sim::{Ngspice, Runner};
use tempfile::TempDir;

fn ngspice() -> bool {
    let found = Ngspice::at("ngspice".into()).is_ok();
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice on this computer");
    }
    found
}

fn fixture(name: &str) -> Circuit {
    let path = format!(
        "{}/../../fixtures/live/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    Circuit::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The two circuits compile, with their knobs, and say what they take
/// from and leave out.
#[test]
fn the_reference_circuits_compile_with_their_knobs() {
    let stack = live::compile(
        &fixture("tone-stack"),
        Library::generic(),
        48_000.0,
        None,
        None,
    )
    .unwrap_or_else(|said| panic!("{said:?}"));
    assert_eq!((stack.model.states, stack.model.variables), (3, 6));
    let names: Vec<&str> = stack
        .controls
        .iter()
        .map(|c| c.reference.as_str())
        .collect();
    assert_eq!(names, ["RV1", "RV2", "RV3"]);
    let kinds: Vec<&str> = stack
        .left_out
        .iter()
        .map(|(kind, _)| kind.as_str())
        .collect();
    assert_eq!(kinds, ["resistor", "capacitor", "potentiometer"]);
    assert_eq!(stack.taken.len(), 7);
    assert!(
        stack
            .taken
            .iter()
            .all(|taken| taken.from.contains("no part is chosen"))
    );

    let eq = live::compile(
        &fixture("equaliser"),
        Library::generic(),
        48_000.0,
        None,
        None,
    )
    .unwrap_or_else(|said| panic!("{said:?}"));
    assert_eq!((eq.model.states, eq.model.variables), (7, 4));
    let amp = eq
        .taken
        .iter()
        .find(|taken| taken.reference == "U1")
        .unwrap();
    assert_eq!(amp.is, "ideal");
    assert!(amp.from.contains("OPAMP_AUDIO"), "{}", amp.from);
    assert!(
        eq.left_out
            .iter()
            .any(|(kind, what)| kind == "opamp" && what.contains("no rails"))
    );

    // What it cannot play it says by the component's name.
    let said = live::compile(
        &Circuit::from_json(
            &std::fs::read_to_string(format!(
                "{}/../../fixtures/circuits/booster.json",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap(),
        )
        .unwrap(),
        Library::generic(),
        48_000.0,
        None,
        None,
    )
    .unwrap_err();
    assert_eq!(
        said,
        ["Q1 is a bipolar transistor: the live engine plays linear circuits only so far"]
    );
}

/// What is stated of each circuit at each rate: the largest difference
/// from ngspice up to 10 kHz and from there to 20 kHz, in decibels,
/// over five positions of each knob. The figures are what was found on
/// 27 December 2026, each rounded up; the reason for the larger ones is
/// the trapezoidal rule, which squeezes the top of the band towards
/// half the rate: at 48 kHz a corner at 15 kHz is played at 13.6 kHz.
/// The tone stack's treble and the equaliser's treble at its ends, where
/// the response is steepest near 20 kHz, show it most; at 96 kHz it is
/// a tenth of that. The op-amp taken as ideal costs under a hundredth
/// of a decibel here: the equaliser's bass knob shows that alone.
const STATED: [(&str, f64, f64, f64); 4] = [
    ("tone-stack", 48_000.0, 0.15, 0.15),
    ("tone-stack", 96_000.0, 0.05, 0.05),
    ("equaliser", 48_000.0, 2.5, 2.5),
    ("equaliser", 96_000.0, 0.4, 0.4),
];

#[tokio::test]
async fn the_live_models_are_within_their_stated_error_of_ngspice_at_five_positions_of_each_knob() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    for (name, rate, to_10k, to_20k) in STATED {
        let circuit = fixture(name);
        let held = live::check(
            &runner,
            Library::generic(),
            &daudio_server::sounds::Library::starter_only(),
            &circuit,
            Path::new(directory.path()),
            &ProjectPath::root(),
            rate,
        )
        .await
        .unwrap_or_else(|said| panic!("{said:?}"));
        // Five positions of each knob.
        let knobs = circuit.controls.len();
        assert_eq!(held.len(), 5 * knobs, "{name}");
        let worst = |of: fn(&live::Held) -> f64| held.iter().map(of).fold(0.0, f64::max);
        let (low, high) = (worst(|one| one.to_10k), worst(|one| one.to_20k));
        eprintln!("{name} at {rate} Hz: {low:.3} dB to 10 kHz, {high:.3} dB to 20 kHz");
        for one in &held {
            eprintln!(
                "  {} at {}: {:.3} dB, {:.3} dB",
                one.control, one.position, one.to_10k, one.to_20k
            );
            assert!(
                one.to_10k <= to_10k && one.to_20k <= to_20k,
                "{name} at {rate} Hz, {} at {}: {} dB to 10 kHz, {} dB to 20 kHz",
                one.control,
                one.position,
                one.to_10k,
                one.to_20k
            );
            assert_eq!(one.meets, one.to_10k <= live::LIMIT);
        }
        // And not far under what is stated: a figure that could be a
        // tenth of itself says nothing.
        assert!(
            high > to_20k / 10.0,
            "{name} at {rate}: {high} against {to_20k}"
        );
    }
}
