//! The live engine against ngspice on the same circuits
//! (`docs/live.md`).
//!
//! The circuits of `fixtures/live/` are ours, as the reference circuits
//! are. ngspice is given the netlist with the parts' full models; the
//! live model is compiled from the same netlist. What is compared is
//! what each does to a small signal from 20 Hz to 20 kHz at five
//! positions of each knob, and, for a circuit that clips, what comes
//! out of it for a 1 kHz sine at three levels and with each knob at its
//! ends: the fundamental and the harmonics. The largest difference, in
//! decibels, is the error that is stated.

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

/// A circuit of `fixtures/live/`, or a reference circuit.
fn text(name: &str) -> String {
    let root = format!("{}/../../fixtures", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(format!("{root}/live/{name}.json"))
        .or_else(|_| std::fs::read_to_string(format!("{root}/circuits/{name}.json")))
        .unwrap()
}

fn fixture(name: &str) -> Circuit {
    Circuit::from_json(&text(name)).unwrap()
}

fn compiled(name: &str) -> live::Live {
    live::compile(&fixture(name), Library::generic(), 48_000.0, None, None)
        .unwrap_or_else(|said| panic!("{name}: {said:?}"))
}

/// The circuits compile, with their knobs, and say what they take from
/// and leave out.
#[test]
fn the_reference_circuits_compile_with_their_knobs() {
    let stack = compiled("tone-stack");
    assert_eq!((stack.model.states, stack.model.variables), (3, 6));
    // Nothing in it bends a signal: it steps once a sample.
    assert_eq!((stack.model.devices.len(), stack.model.over), (0, 1));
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

    // The equaliser's op-amp is its model, part by part: the two
    // diodes that stop it at its supplies are devices.
    let eq = compiled("equaliser");
    assert_eq!((eq.model.variables, eq.model.devices.len()), (4, 2));
    let amp = eq
        .taken
        .iter()
        .find(|taken| taken.reference == "U1")
        .unwrap();
    assert!(amp.from.contains("OPAMP_AUDIO"), "{}", amp.from);
    assert!(
        amp.from.contains("the 12 parts of the model"),
        "{}",
        amp.from
    );
    assert!(eq.left_out.iter().any(|(kind, _)| kind == "opamp"));

    // A device says which model its figures are from, and that the
    // model is the chosen part's.
    let booster = compiled("booster");
    let transistor = booster
        .taken
        .iter()
        .find(|taken| taken.reference == "Q1")
        .unwrap();
    assert!(
        transistor.is.contains("BF 4.5e2") && transistor.is.contains("CJE 11.0 pF"),
        "{}",
        transistor.is
    );
    assert!(
        transistor.from.contains("QN_SMALL") && transistor.from.contains("2N5088"),
        "{}",
        transistor.from
    );
    assert_eq!(transistor.part.as_deref(), Some("2N5088"));
    assert!(
        booster.advised > 1 && booster.advice.contains("bend"),
        "{}",
        booster.advice
    );
    // Asked to step another number of times, it does, and the advice
    // stays.
    let once =
        live::compile_stepping(&fixture("booster"), Library::generic(), 48_000.0, Some(1)).unwrap();
    assert_eq!((once.model.over, once.advised), (1, booster.advised));
    assert_ne!(once.shape, booster.shape);
    let overdrive = compiled("overdrive");
    assert_eq!(overdrive.model.devices.len(), 8);
    for name in ["clipper", "fuzz"] {
        assert_eq!(compiled(name).model.devices.len(), 2, "{name}");
    }

    // What it cannot play it says by the component's name.
    let said = live::compile(
        &fixture("tube-amp"),
        Library::generic(),
        48_000.0,
        None,
        None,
    )
    .unwrap_err();
    assert!(
        said.iter()
            .any(|one| one == "T1 is coupled windings: the live engine does not play one yet")
            && said.iter().any(|one| one.starts_with(
                "V1a is a subcircuit: x_v1a.be1 of its model triode_12ax7 is a source set by an \
                 expression that is not a sum of voltages"
            )),
        "{said:?}"
    );
}

/// What is stated of each circuit at each rate: the largest difference
/// from ngspice up to 10 kHz and from there to 20 kHz, in decibels,
/// over five positions of each knob and every position of a switch,
/// each stepping as often as is advised for it. Found on 27 December
/// 2026 and rounded up: the tone stack 0.108 and 0.110 dB at 48 kHz,
/// 0.028 and 0.029 at 96 kHz; the equaliser 0.204 and 0.654 dB at
/// 48 kHz, 0.050 and 0.160 at 96 kHz; the clipper nothing to three
/// places; the booster 0.034 and 0.049 dB; the overdrive 0.113 and
/// 0.622 dB; the fuzz 0.000 and 0.006 dB.
///
/// A circuit with nothing that bends steps once a sample, and its
/// difference is the trapezoidal rule's, which squeezes the top of the
/// band towards half the rate: a quarter at twice the rate, as the tone
/// stack's is. The others step twice or four times a sample, which
/// leaves what the advice allows (`STEPPED_WITHIN`) of that squeeze at
/// the top; the equaliser, whose op-amp is now its model part by part
/// and so steps twice, shows it only with its treble at either end,
/// where the response is steepest at the top.
const STATED: [(&str, f64, f64, f64); 8] = [
    ("tone-stack", 48_000.0, 0.15, 0.15),
    ("tone-stack", 96_000.0, 0.05, 0.05),
    ("equaliser", 48_000.0, 0.25, 0.7),
    ("equaliser", 96_000.0, 0.06, 0.2),
    ("clipper", 48_000.0, 0.01, 0.01),
    ("booster", 48_000.0, 0.05, 0.06),
    ("overdrive", 48_000.0, 0.15, 0.7),
    ("fuzz", 48_000.0, 0.01, 0.01),
];

fn runner(directory: &TempDir) -> Runner {
    Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {})
}

#[tokio::test]
async fn the_live_models_are_within_their_stated_error_of_ngspice_at_five_positions_of_each_knob() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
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
            None,
        )
        .await
        .unwrap_or_else(|said| panic!("{said:?}"));
        // Five positions of each knob, and each of a switch's.
        let places: usize = live::compile(&circuit, Library::generic(), rate, None, None)
            .unwrap()
            .controls
            .iter()
            .map(|control| {
                if control.positions == ["rotation"] {
                    5
                } else {
                    control.positions.len()
                }
            })
            .sum();
        assert_eq!(held.len(), places, "{name}");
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
        assert!(held.iter().all(|one| one.meets), "{name} at {rate}");
        // And not far under what is stated: a figure that could be a
        // tenth of itself says nothing. A hundredth of a decibel is
        // stated of a circuit that differs by less.
        assert!(
            high > to_20k / 10.0 || to_20k <= 0.01,
            "{name} at {rate}: {high} against {to_20k}"
        );
    }
}

async fn bent(runner: &Runner, directory: &TempDir, circuit: &Circuit) -> Vec<live::Bent> {
    live::bent(
        runner,
        Library::generic(),
        &daudio_server::sounds::Library::starter_only(),
        circuit,
        Path::new(directory.path()),
        &ProjectPath::root(),
        48_000.0,
        None,
    )
    .await
    .unwrap_or_else(|said| panic!("{said:?}"))
}

/// What is stated of each circuit that clips, at 48 kHz and stepping as
/// advised: the largest difference from ngspice of the fundamental of a
/// 1 kHz sine and of its harmonics to the fifth, in decibels, at 10 mV,
/// 100 mV and 1 V and, at 100 mV, with each control at each end. Found
/// on 27 December 2026 and rounded up: the clipper nothing to three
/// places; the booster 0.007 and 0.150 dB; the overdrive 0.002 and
/// 0.021 dB; the fuzz 0.014 and 0.139 dB.
///
/// What is left is the two programs' arithmetic: ngspice chooses its
/// own steps and stops at its usual tolerances, and the two waveforms
/// are 35 to 75 dB apart. A harmonic more than 40 dB below the
/// fundamental is given and not judged (`live::FLOOR`).
const BENT: [(&str, f64, f64); 4] = [
    ("clipper", 0.01, 0.01),
    ("booster", 0.02, 0.2),
    ("overdrive", 0.01, 0.05),
    ("fuzz", 0.03, 0.2),
];

#[tokio::test]
async fn the_live_models_bend_a_sine_as_ngspice_does_at_three_levels_and_each_knobs_ends() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    for (name, fundamental, harmonics) in BENT {
        let circuit = fixture(name);
        let found = bent(&runner, &directory, &circuit).await;
        // Three levels, and two ends of each knob or a switch's other
        // positions.
        assert!(found.len() >= 3 + circuit.controls.len(), "{name}");
        assert_eq!(
            found
                .iter()
                .map(|one| one.level)
                .take(3)
                .collect::<Vec<_>>(),
            live::LEVELS
        );
        let worst = |of: fn(&live::Bent) -> f64| found.iter().map(of).fold(0.0, f64::max);
        eprintln!(
            "{name}: fundamental {:.3} dB, harmonics {:.3} dB",
            worst(|one| one.fundamental),
            worst(|one| one.harmonics)
        );
        for one in &found {
            eprintln!(
                "  {} V {} at {}: {:.3} dB, {:.3} dB, distortion {:.3} % and ngspice's {:.3} %, \
                 the waveforms {:.1} dB apart",
                one.level,
                one.control,
                one.position,
                one.fundamental,
                one.harmonics,
                100.0 * one.thd_live,
                100.0 * one.thd_ngspice,
                one.wave
            );
            assert!(
                one.fundamental <= fundamental && one.harmonics <= harmonics && one.meets,
                "{name}: {one:?}"
            );
        }
        // Each of them clips at the hottest level: there is something
        // to compare.
        assert!(found[2].thd_ngspice > 0.02, "{name}: {:?}", found[2]);
    }
}

/// Two real diodes in the same clipper: the 1N914's model and the
/// 1N5817's, a Schottky diode that conducts some 0.3 V sooner. The live
/// model takes each from the part's own model, so what comes out
/// changes with the part as it does in ngspice: lower, and bent from a
/// lower level.
#[tokio::test]
async fn two_real_diodes_in_the_same_clipper_differ_in_the_live_model_as_in_ngspice() {
    let silicon = fixture("clipper");
    let swapped = text("clipper")
        .replace("D_SIGNAL", "D_SCHOTTKY")
        .replace("1N914", "1N5817");
    let schottky = Circuit::from_json(&swapped).unwrap();
    // Each says which part's model it took, and the figures differ.
    let said = |circuit: &Circuit| {
        let live = live::compile(circuit, Library::generic(), 48_000.0, None, None).unwrap();
        let diode = live
            .taken
            .iter()
            .find(|taken| taken.reference == "D1")
            .unwrap()
            .clone();
        (diode.is, diode.from)
    };
    let (of_silicon, from_silicon) = said(&silicon);
    let (of_schottky, from_schottky) = said(&schottky);
    assert!(
        of_silicon.contains("IS 2.50 nA") && from_silicon.contains("1N914"),
        "{of_silicon}"
    );
    assert!(
        of_schottky.contains("IS 100 nA") && from_schottky.contains("1N5817"),
        "{of_schottky}"
    );
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let one = bent(&runner, &directory, &silicon).await;
    let other = bent(&runner, &directory, &schottky).await;
    let decibels = |a: f64, b: f64| 20.0 * (a / b).log10();
    for (a, b) in one.iter().zip(&other).take(3) {
        assert!(a.meets && b.meets, "{a:?} {b:?}");
        let theirs = decibels(b.out_ngspice, a.out_ngspice);
        let ours = decibels(b.out_live, a.out_live);
        eprintln!(
            "{} V: the Schottky's fundamental is {theirs:.3} dB from the silicon diode's in \
             ngspice and {ours:.3} dB in the live model; distortion {:.3} % and {:.3} % in \
             ngspice, {:.3} % and {:.3} % live",
            a.level,
            100.0 * a.thd_ngspice,
            100.0 * b.thd_ngspice,
            100.0 * a.thd_live,
            100.0 * b.thd_live
        );
        // The change from one part to the other is the same in both to
        // a hundredth of a decibel.
        assert!((theirs - ours).abs() < 0.01, "{theirs} {ours}");
        assert!(
            (b.thd_live - b.thd_ngspice).abs() < 0.002
                && (a.thd_live - a.thd_ngspice).abs() < 0.002
        );
    }
    // At 100 mV the silicon pair barely conducts and the Schottky pair
    // clips; at 1 V both clip, the Schottky pair lower by more than
    // 3 dB.
    assert!(one[1].thd_ngspice < 0.001 && other[1].thd_ngspice > 0.01);
    assert!(one[1].thd_live < 0.001 && other[1].thd_live > 0.01);
    assert!(decibels(other[2].out_live, one[2].out_live) < -3.0);
}
