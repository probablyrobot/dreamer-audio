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

/// A model that was made is remembered by what it was made of, so that
/// one thing played makes it once. What it is made of is the whole
/// circuit and its models: a value that changes makes another model,
/// a part chosen for a component, which no netlist says, is said by
/// the model made after it, and the first circuit again is the first
/// model again.
#[test]
fn a_model_is_remembered_by_all_it_is_made_of() {
    let made = |circuit: &Circuit| {
        live::compile(circuit, Library::generic(), 48_000.0, None, None).unwrap()
    };
    let first = fixture("booster");
    let was = made(&first);
    let changed = |ours: &str, theirs: &str| {
        let text = text("booster");
        assert_eq!(text.matches(ours).count(), 1, "{ours}");
        Circuit::from_json(&text.replace(ours, theirs)).unwrap()
    };
    let other = made(&changed(
        r#""ref": "R2", "kind": "resistor", "value": "10k""#,
        r#""ref": "R2", "kind": "resistor", "value": "12k""#,
    ));
    assert_ne!(was.model.to_bytes(), other.model.to_bytes());
    let chosen = made(&changed(
        r#""ref": "R2", "kind": "resistor", "value": "10k""#,
        r#""ref": "R2", "kind": "resistor", "part": "a-part-of-ours", "value": "10k""#,
    ));
    assert_eq!(was.model.to_bytes(), chosen.model.to_bytes());
    let part = |live: &live::Live| {
        live.taken
            .iter()
            .find(|taken| taken.reference == "R2")
            .unwrap()
            .part
            .clone()
    };
    assert_eq!(part(&was), None);
    assert_eq!(part(&chosen).as_deref(), Some("a-part-of-ours"));
    let again = made(&first);
    assert_eq!(was.model.to_bytes(), again.model.to_bytes());
    assert_eq!(part(&again), None);
    assert_eq!(was.advised, again.advised);
    // And the full scale found for it is the same asked twice, and
    // another for another level going in.
    let scale = |into: f64| live::full_scale(&was.model, &was.controls, into);
    assert_eq!(scale(0.1), scale(0.1));
    assert!(scale(1.0) > scale(0.1));
}

/// Where a circuit's knobs stand is known without making its model,
/// and so is whether a model that plays is still its model: what is
/// said so is what the model made says, for every circuit here. A knob
/// turned or a switch thrown leaves what the model is made of as it
/// was, and the model made after, stepping as often, is the one before
/// with its knobs turned; a value changed does not.
#[test]
fn where_the_knobs_stand_is_known_without_making_the_model() {
    use daudio_core::circuit::Setting;
    let library = Library::generic();
    let stand = |circuit: &Circuit| live::stand(circuit, library, 48_000.0, None, None).unwrap();
    let mut turned = 0;
    for name in [
        "booster",
        "tone-stack",
        "clipper",
        "distortion",
        "equaliser",
        "fuzz",
        "preamp",
        "stages",
    ] {
        let circuit = fixture(name);
        let was = compiled(name);
        let stood = stand(&circuit);
        assert_eq!(stood.controls, was.controls, "{name}");
        for index in 0..circuit.controls.len() {
            let mut other = circuit.clone();
            match &mut other.controls[index].setting {
                Setting::Rotation(turn) => *turn = if *turn < 0.5 { 0.83 } else { 0.17 },
                Setting::Position(position) => {
                    let reference = &circuit.controls[index].reference;
                    let all = &was
                        .controls
                        .iter()
                        .find(|control| control.reference == *reference)
                        .unwrap_or_else(|| panic!("{name}: {reference} is no knob of the model"))
                        .positions;
                    *position = all.iter().find(|one| *one != position).unwrap().clone();
                }
            }
            let now = stand(&other);
            assert_eq!(now.still, stood.still, "{name}, control {index}");
            assert_ne!(now.controls, stood.controls, "{name}, control {index}");
            let made = live::compile_stepping(&other, library, 48_000.0, Some(was.model.over))
                .unwrap_or_else(|said| panic!("{name}: {said:?}"));
            assert_eq!(made.controls, now.controls, "{name}, control {index}");
            assert_eq!(made.shape, was.shape, "{name}, control {index}");
            // The model before with its knobs turned is the model
            // made after, to the last byte.
            let mut before = was.model.clone();
            for (control, stands) in before.controls.iter_mut().zip(&now.controls) {
                control.at = stands.at;
            }
            assert_eq!(
                before.to_bytes(),
                made.model.to_bytes(),
                "{name}, control {index}"
            );
            turned += 1;
        }
        // How often it is asked to step, and the rate, are of what it
        // is made of.
        assert_ne!(
            live::stand(&circuit, library, 48_000.0, Some(8), None)
                .unwrap()
                .still,
            stood.still,
            "{name}"
        );
        assert_ne!(
            live::stand(&circuit, library, 44_100.0, None, None)
                .unwrap()
                .still,
            stood.still,
            "{name}"
        );
    }
    assert!(turned >= 12, "{turned}");
    // A value changed is another model.
    let text = text("booster");
    let (ours, theirs) = (
        r#""ref": "R2", "kind": "resistor", "value": "10k""#,
        r#""ref": "R2", "kind": "resistor", "value": "12k""#,
    );
    assert_eq!(text.matches(ours).count(), 1);
    let other = Circuit::from_json(&text.replace(ours, theirs)).unwrap();
    assert_ne!(stand(&other).still, stand(&fixture("booster")).still);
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
        transistor.is.contains("BF 450") && transistor.is.contains("CJE 11.0 pF"),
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

    // The tube amplifier compiles, its output transformer as the three
    // coupled windings the netlist has: eight valves in one group.
    let amp = compiled("tube-amp");
    eprintln!("the tube amplifier: {} {:?}", amp.advice, amp.left_out);
    assert_eq!((amp.model.states, amp.model.devices.len()), (54, 18));
    assert_eq!(amp.model.blocks.len(), 1);
    assert!(
        amp.left_out
            .iter()
            .any(|(kind, what)| kind == "transformer" && what.contains("saturation")),
        "{:?}",
        amp.left_out
    );
    // The power amplifier compiles: it has nodes that only transistors
    // hold, between one and the one stacked on it, and was refused by
    // the name of the first of them. Its 61 devices are one group.
    let amp = compiled("power-amp");
    eprintln!("the power amplifier: {}", amp.advice);
    assert_eq!((amp.model.states, amp.model.devices.len()), (17, 61));
    assert_eq!(amp.model.blocks.len(), 1);
    // What the engine cannot play it says, by the part's name.
    let text = text("booster");
    let transistor = r#""kind": "npn", "model": "QN_SMALL", "part": "2N5088", "pins": {"c": "c", "b": "b", "e": "gnd"}"#;
    assert!(text.contains(transistor));
    let mosfet = Circuit::from_json(&text.replace(
        transistor,
        r#""kind": "mosfet_n", "model": "MN_SMALL", "pins": {"d": "c", "g": "b", "s": "gnd"}"#,
    ))
    .unwrap();
    let said = live::compile(&mosfet, Library::generic(), 48_000.0, None, None).unwrap_err();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("Q1")
            && said[0].contains("a MOSFET: the live engine does not play one yet"),
        "{said:?}"
    );
}

/// What is stated of each circuit at each rate: the largest difference
/// from ngspice up to 10 kHz and from there to 20 kHz, in decibels,
/// over five positions of each knob and every position of a switch,
/// each stepping as often as is advised for it. Found on 29 December
/// 2026 and rounded up, every one within the limit over the whole
/// band: the tone stack, once a sample, 0.108 and 0.110 dB at 48 kHz,
/// 0.028 and 0.029 at 96 kHz; the equaliser 0.050 and 0.160 dB, four
/// times a sample at 48 kHz and twice at 96 kHz; the clipper, twice,
/// nothing to three places; the booster, four times, 0.017 and
/// 0.026 dB; the overdrive, eight times, 0.028 and 0.153 dB; the fuzz,
/// four times, 0.000 and 0.006 dB; the preamp, whose three triodes
/// step eight times, 0.016 and 0.113 dB; the distortion, four times,
/// 0.063 and 0.319 dB; the tube amplifier, eight times, 0.026 and
/// 0.448 dB.
///
/// Until that day the stepping was advised from the gain up to 10 kHz
/// with the controls as they stood, and nothing was judged above it.
/// Stepping as that advised, the figures from 10 to 20 kHz were 0.654
/// dB for the equaliser (twice a sample, with its treble at either
/// end, where the response is steepest at the top), 0.622 dB for the
/// overdrive and 0.464 dB for the preamp (four times), 1.386 dB for the
/// distortion (twice) and 1.734 dB for the tube amplifier (four times):
/// the trapezoidal rule squeezes the top of the band towards half the
/// rate at which a model steps, the more the steeper the response is
/// there. The advice now judges the gain to 20 kHz with each control
/// at each end as well, and those five step twice as often.
///
/// A circuit with nothing that bends steps once a sample where that is
/// within what the advice allows (`STEPPED_WITHIN`), as the tone stack
/// is; its difference is that squeeze, a quarter at twice the rate.
const STATED: [(&str, f64, f64, f64); 11] = [
    ("tube-amp", 48_000.0, 0.05, 0.5),
    ("preamp", 48_000.0, 0.03, 0.15),
    ("distortion", 48_000.0, 0.1, 0.4),
    ("tone-stack", 48_000.0, 0.15, 0.15),
    ("tone-stack", 96_000.0, 0.05, 0.05),
    ("equaliser", 48_000.0, 0.06, 0.2),
    ("equaliser", 96_000.0, 0.06, 0.2),
    ("clipper", 48_000.0, 0.01, 0.01),
    ("booster", 48_000.0, 0.02, 0.03),
    ("overdrive", 48_000.0, 0.05, 0.2),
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
            assert_eq!(one.meets, one.to_10k.max(one.to_20k) <= live::LIMIT);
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
    bent_at(runner, directory, circuit, None).await
}

/// As [`bent`], stepping so many times a sample.
async fn bent_at(
    runner: &Runner,
    directory: &TempDir,
    circuit: &Circuit,
    over: Option<usize>,
) -> Vec<live::Bent> {
    live::bent(
        runner,
        Library::generic(),
        &daudio_server::sounds::Library::starter_only(),
        circuit,
        Path::new(directory.path()),
        &ProjectPath::root(),
        48_000.0,
        over,
    )
    .await
    .unwrap_or_else(|said| panic!("{said:?}"))
}

/// What is stated of each circuit that clips, at 48 kHz and stepping as
/// advised: the levels of the 1 kHz sine it is held at, as so many
/// times a guitar's 10 mV, 100 mV and 1 V, and the largest difference
/// from ngspice of the fundamental and of a harmonic, in decibels, at
/// those three and, at the middle one, with each control at each end.
/// Found on 29 December 2026 and rounded up: the clipper nothing to
/// three places; the booster 0.001 and 0.057 dB; the overdrive 0.001
/// and 0.027 dB; the preamp 0.001 and 0.138 dB (its fifteenth harmonic
/// at 1 V, 39 dB under the fundamental), with 47.951 % of distortion
/// there where ngspice has 47.963 %; the distortion 0.000 and
/// 0.074 dB; the fuzz 0.013 and 0.446 dB.
///
/// The fuzz's 0.446 dB is its eleventh harmonic with the fuzz full up,
/// stepping the four times it is advised; as it stands it is within
/// 0.225 dB. That is 0.054 dB inside the limit, which is less than a
/// harmonic moves from one build of ngspice to another, so whether it
/// meets the limit there is said by the check and not held here: what
/// is held is that it is within 0.6 dB.
///
/// These are not the figures of 27 December, and the reason is the
/// rule and not the models. Until now the harmonics from the second to
/// the fifth were judged, a number that was nobody's; now every one up
/// to 20 kHz is, the band a model is judged in, which for 1 kHz is
/// nineteen of them, and the high ones are where stepping shows. And
/// ngspice was run at its usual tolerance, where its own answer moves
/// by as much as some of these differences; it is run twice now, with
/// `reltol` at 1e-5 and at 1e-4, and a harmonic is judged where the two
/// agree within 0.1 dB (`live::AGREES`).
///
/// The distortion is held at a tenth of a guitar's levels: its
/// fixture says nothing of what feeds it, and with a gain of up to two
/// thousand it bends 10 mV already.
///
/// A harmonic more than 40 dB below the fundamental is given and not
/// judged (`live::FLOOR`).
const BENT: [(&str, f64, f64, f64); 6] = [
    ("preamp", 1.0, 0.01, 0.25),
    ("distortion", 0.1, 0.01, 0.15),
    ("clipper", 1.0, 0.01, 0.01),
    ("booster", 1.0, 0.01, 0.12),
    ("overdrive", 1.0, 0.01, 0.06),
    ("fuzz", 1.0, 0.03, 0.6),
];

/// The harmonic of those judged that is furthest from ngspice's: which
/// it is, and how far under the fundamental ngspice has it.
fn furthest(one: &live::Bent) -> (usize, f64) {
    one.live
        .iter()
        .zip(&one.ngspice)
        .zip(&one.judged)
        .enumerate()
        .filter(|(_, (_, judged))| **judged)
        .map(|(at, ((live, ngspice), _))| (at + 2, (live - ngspice).abs(), *ngspice))
        .fold(
            (0, 0.0, 0.0),
            |most, one| if one.1 > most.1 { one } else { most },
        )
        .pipe(|(at, _, level)| (at, level))
}

trait Pipe: Sized {
    fn pipe<T>(self, with: impl FnOnce(Self) -> T) -> T {
        with(self)
    }
}

impl<T> Pipe for T {}

#[tokio::test]
async fn the_live_models_bend_a_sine_as_ngspice_does_at_three_levels_and_each_knobs_ends() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    for (name, by, fundamental, harmonics) in BENT {
        let circuit = fixture(name);
        let found = bent(&runner, &directory, &circuit).await;
        // Three levels, and two ends of each knob or a switch's other
        // positions.
        assert!(found.len() >= 3 + circuit.controls.len(), "{name}");
        for (one, usual) in found.iter().zip(live::LEVELS) {
            assert!(
                (one.level / (usual * by) - 1.0).abs() < 1e-9,
                "{name}: {}",
                one.level
            );
        }
        let worst = |of: fn(&live::Bent) -> f64| found.iter().map(of).fold(0.0, f64::max);
        eprintln!(
            "{name}: fundamental {:.3} dB, harmonics {:.3} dB",
            worst(|one| one.fundamental),
            worst(|one| one.harmonics)
        );
        for one in &found {
            let (which, under) = furthest(one);
            eprintln!(
                "  {} V {} at {}: {:.3} dB, {:.3} dB (harmonic {which}, at {under:.1} dB), \
                 distortion {:.3} % and ngspice's {:.3} %, the waveforms {:.1} dB apart; \
                 ngspice from itself {:.4} dB at the fundamental, {} of {} harmonics judged",
                one.level,
                one.control,
                one.position,
                one.fundamental,
                one.harmonics,
                100.0 * one.thd_live,
                100.0 * one.thd_ngspice,
                one.wave,
                one.own,
                one.judged.iter().filter(|judged| **judged).count(),
                one.judged.len()
            );
            // Every harmonic up to 20 kHz is there, and ngspice agrees
            // with itself on the fundamental.
            assert_eq!(one.ngspice.len(), 19, "{name}");
            assert!(one.own <= live::AGREES, "{name}: {one:?}");
            assert!(
                one.fundamental <= fundamental && one.harmonics <= harmonics,
                "{name}: {one:?}"
            );
            // It meets the limit wherever its bound leaves no doubt of
            // it and ngspice has settled on every harmonic, which is
            // the build of ngspice's doing.
            assert!(
                one.meets || one.unsettled > 0 || harmonics > live::BENT_LIMIT,
                "{name}: {one:?}"
            );
            assert_eq!(one.meets, one.why.is_empty(), "{name}: {one:?}");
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

/// A part of the seed, as a catalogue that was just made has it.
fn seeded(id: &str) -> daudio_core::parts::Part {
    daudio_core::parts::seed()
        .into_iter()
        .find(|part| part.id == id)
        .unwrap()
}

/// Two real op-amps in the same distortion: the TL071 and the OP07,
/// each written as a model from the figures its record states (3 MHz
/// and 13 V/us; 600 kHz and 0.3 V/us), which is the model ngspice runs
/// and the one the live engine plays part by part. The stage has a gain
/// of some hundreds and clips at its supplies, so what comes out is the
/// op-amp's: a 3 kHz sine of 10 mV is clipped by the fast one and comes
/// out of the slow one clean and smaller, there being no gain left at
/// 3 kHz; driven harder, the slow one's edges are its slew rate's and
/// its fifth harmonic is some 3.5 dB lower. The live model changes with
/// the part as ngspice does.
///
/// Both step four times a sample here. The fast op-amp's edges are
/// steep enough that at twice, which is what is advised for it from a
/// 1 kHz sine, its harmonics of 3 kHz are 0.6 to 1.0 dB from ngspice's
/// for what folds back; at four times 0.42 dB and at eight 0.03 dB,
/// found on 27 December 2026.
#[tokio::test]
async fn two_real_op_amps_in_the_same_distortion_differ_in_the_live_model_as_in_ngspice() {
    let mut models = String::new();
    let mut said = Vec::new();
    for id in ["TL071", "OP07"] {
        let record = daudio_server::reduce::stated(&seeded(id), "2026-12-27").unwrap();
        assert_eq!(record.problems(), Vec::<String>::new());
        models.push_str(&format!(
            "*> for: opamp; what: {id} as its record states it\n{}\n",
            record.card(&format!("{id}_LIVE"))
        ));
        said.push((record.figures(), record.note.clone()));
    }
    // Each says its own figures, and which were ours for want of the
    // record's.
    assert!(
        said[0]
            .0
            .starts_with("GBW 5.25 MHz, SLEW 20.0 V/µs, AOL 106 dB"),
        "{}",
        said[0].0
    );
    assert!(
        said[1].0.starts_with("GBW 600 kHz, SLEW 300 mV/µs"),
        "{}",
        said[1].0
    );
    assert!(
        said[1].1.contains(
            "The record does not state, and ours are used for: IB 0 A, CIN 3.00 pF, ROUT 100 Ω."
        ),
        "{}",
        said[1].1
    );
    let ours = Library::parse(&models).unwrap();
    let library = Library::default()
        .with(
            Library::generic()
                .models()
                .cloned()
                .chain(ours.models().cloned()),
        )
        .unwrap();
    let with = |id: &str| {
        Circuit::from_json(
            &text("distortion")
                .replace("OPAMP_JFET", &format!("{id}_LIVE"))
                .replace("\"TL071\"", &format!("\"{id}\"")),
        )
        .unwrap()
    };
    let (fast, slow) = (with("TL071"), with("OP07"));
    for (circuit, model) in [(&fast, "TL071_LIVE"), (&slow, "OP07_LIVE")] {
        let live = live::compile(circuit, &library, 48_000.0, None, None).unwrap();
        let taken = live
            .taken
            .iter()
            .find(|taken| taken.reference == "U1")
            .unwrap();
        assert!(
            taken.is.starts_with(model) && taken.is.ends_with("part by part"),
            "{}",
            taken.is
        );
    }
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let mut found = Vec::new();
    for circuit in [&fast, &slow] {
        found.push(
            // At 10 mV, 100 mV and 1 V, which are asked for: left to
            // itself this circuit, whose input is not said to be a
            // guitar, is held a tenth as loud.
            live::bent_with(
                &runner,
                &library,
                &daudio_server::sounds::Library::starter_only(),
                circuit,
                Path::new(directory.path()),
                &ProjectPath::root(),
                48_000.0,
                Some(4),
                live::Asked {
                    tone: Some(3000.0),
                    levels: Some(live::LEVELS),
                    ..live::Asked::default()
                },
            )
            .await
            .unwrap_or_else(|said| panic!("{said:?}")),
        );
    }
    let decibels = |a: f64, b: f64| 20.0 * (a / b).log10();
    for (a, b) in found[0].iter().zip(&found[1]).take(3) {
        assert!(a.meets && b.meets, "{a:?} {b:?}");
        let theirs = decibels(b.out_ngspice, a.out_ngspice);
        let ours = decibels(b.out_live, a.out_live);
        eprintln!(
            "{} V: the OP07's fundamental is {theirs:.3} dB from the TL071's in ngspice and \
             {ours:.3} dB in the live model; distortion {:.3} % and {:.3} % in ngspice, {:.3} % \
             and {:.3} % live; the fifth harmonic {:.2} and {:.2} dB in ngspice, {:.2} and \
             {:.2} dB live",
            a.level,
            100.0 * a.thd_ngspice,
            100.0 * b.thd_ngspice,
            100.0 * a.thd_live,
            100.0 * b.thd_live,
            a.ngspice[3],
            b.ngspice[3],
            a.live[3],
            b.live[3]
        );
        // The change from one part to the other is the same in both to
        // a twentieth of a decibel, and the distortion of each to one
        // part in a hundred of the signal.
        assert!((theirs - ours).abs() < 0.05, "{theirs} {ours}");
        assert!(
            (a.thd_live - a.thd_ngspice).abs() < 0.01 && (b.thd_live - b.thd_ngspice).abs() < 0.01
        );
    }
    // At 10 mV the fast one clips and the slow one has not the gain
    // left at 3 kHz to clip as hard: a fifth of the distortion, and
    // more than 3 dB lower.
    let (a, b) = (&found[0][0], &found[1][0]);
    assert!(a.thd_ngspice > 0.15 && a.thd_live > 0.15, "{a:?}");
    assert!(b.thd_ngspice < 0.05 && b.thd_live < 0.05, "{b:?}");
    assert!(decibels(b.out_ngspice, a.out_ngspice) < -3.0);
    assert!(decibels(b.out_live, a.out_live) < -3.0);
    // At 100 mV and at 1 V both clip, and the slow one's fifth harmonic
    // is lower by its slew rate: by the same in both to half a decibel.
    // At 100 mV that is more than 2 dB; at 1 V, where both are driven
    // square, under 1 dB.
    for (at, least) in [(1, -2.0), (2, -0.4)] {
        let (a, b) = (&found[0][at], &found[1][at]);
        let theirs = b.ngspice[3] - a.ngspice[3];
        let ours = b.live[3] - a.live[3];
        assert!(theirs < least && ours < least, "{theirs} {ours}");
        assert!((theirs - ours).abs() < 0.5, "{theirs} {ours}");
    }
}

/// The ideal op-amp is a model like another, chosen where what a
/// circuit owes its op-amp is to be heard, and said when it is what
/// plays: the distortion with it has the gain its resistors set, at any
/// frequency, and nothing to stop at.
#[test]
fn an_ideal_op_amp_is_a_model_that_is_chosen_and_said() {
    let circuit =
        Circuit::from_json(&text("distortion").replace("OPAMP_JFET", "OPAMP_IDEAL")).unwrap();
    let live = live::compile(&circuit, Library::generic(), 48_000.0, None, None).unwrap();
    let said = live
        .taken
        .iter()
        .find(|taken| taken.reference == "U1")
        .unwrap();
    assert_eq!(
        said.is,
        "OPAMP_IDEAL, ideal: the model is only a gain, with no pole, no slew limit and no \
         supplies to stop at"
    );
    // Nothing in it bends: it steps once a sample.
    assert_eq!(live.model.devices.len(), 0);
    // The one that comes with the fixture is played part by part, and
    // is not said to be ideal.
    let real = compiled("distortion");
    let said = real
        .taken
        .iter()
        .find(|taken| taken.reference == "U1")
        .unwrap();
    assert_eq!(said.is, "OPAMP_JFET, part by part");
    assert_eq!(real.model.devices.len(), 3);
}

/// With a catalogue, the op-amp that plays is the one ngspice is
/// given: the model written from its part's own figures, and not its
/// class's as it is.
#[test]
fn the_live_model_plays_an_op_amp_written_from_its_parts_figures() {
    let library = Library::generic()
        .clone()
        .with_parts(&daudio_core::parts::seed());
    let live = live::compile(&fixture("distortion"), &library, 48_000.0, None, None)
        .unwrap_or_else(|said| panic!("{said:?}"));
    let said = live
        .taken
        .iter()
        .find(|taken| taken.reference == "U1")
        .unwrap();
    assert_eq!(said.is, "OPAMP_JFET_OF_U1, part by part");
    // Its clamps and its input stage bend, as the class's do.
    assert_eq!(live.model.devices.len(), 3);
}

/// The tube amplifier whole against ngspice with a sine, stepping the
/// eight times a sample it is advised, found on 29 December 2026. At
/// 10 mV it meets the limit: the fundamental within 0.001 dB and the
/// harmonics within 0.036 dB. **From 100 mV on it does not**: as its
/// knobs stand the fundamental is 0.096 dB off and a harmonic
/// 0.727 dB, at 1 V 0.432 and 6.483 dB, and at 100 mV with a knob at
/// an end as much as 0.350 and 4.863 dB (the last knob full up). Of
/// the twelve knob ends two meet it. The solver has an answer for
/// every step of these.
///
/// On the same day, before, it was said to meet the limit at 100 mV:
/// 0.023 and 0.323 dB, on another computer 0.375, with a bound of 0.45
/// put here because ngspice's own fifth harmonic of that sine moved
/// 0.9 dB with its tolerance. That was the reference's doing, twice
/// over. ngspice at its usual `reltol` of 1e-3 had not settled: its
/// fundamental for this sine is 39.145 V there, 39.409 V at 1e-4,
/// 39.475 V at 1e-5, 39.488 V at 1e-6 and 39.486 V at 1e-7, and its
/// fifth harmonic -22.82, -22.03, -21.85, -21.80 and -21.81 dB. The
/// model, at 39.04 V and -23.12 dB, was near the unsettled answer and
/// is 0.1 and 1.3 dB from the settled one. And only the harmonics to
/// the fifth were judged, where now all up to 20 kHz are. So ngspice
/// is run at 1e-5 and again at 1e-4, a harmonic is judged where the
/// two agree within 0.1 dB, and the special bound is gone.
///
/// What is left is the stepping, and stepping more often does not
/// end it. Sixteen steps a sample are offered since 1 January 2027, to
/// whoever asks and never as advice, and a sine that is over the limit
/// is played at them too against the same answers of ngspice. Found
/// that day: at 100 mV with the knobs as they stand 0.023 and 0.274 dB
/// where eight steps have 0.096 and 0.727; with a knob at an end, ten
/// of the twelve within the limit for the harmonics that are judged
/// where eight steps have two, the other two being the third knob full
/// up at 0.520 dB and the last full up at 2.970 dB (17 of its harmonics
/// not settled by ngspice); and at 1 V 0.079 and 3.528 dB where eight
/// have 0.418 and 5.836. So at 1 V and with the last knob full up no
/// stepping there is brings it inside, and the check says that, and
/// that the render is the exact one. Six of the fifteen meet the limit
/// at sixteen, ngspice having settled on all that is judged of them,
/// and three at eight.
///
/// Thirty-two steps were not offered, being worse: 11 of the 15 within
/// the limit for what is judged where sixteen had 13, measured so, since a
/// step the solver has no answer for keeps the last, and there are
/// more of those the shorter the step is (none at eight, 1 at sixteen
/// and 114 at thirty-two in 60 ms of the 1 V sine). Why it does not go
/// to ngspice's answer: the output valves cut off into the leakage of
/// the transformer, and what comes of that is fast. With every step
/// that an estimate of its error found too long taken as two halves,
/// eight deep, the same equations are within 0.03 dB at 100 mV and
/// 0.04 dB at 1 V, at 354 and 716 times real time, which is what
/// ngspice takes (about 550 times): the equations are right, and
/// following that edge is what costs, for ngspice as for this.
///
/// These are the harmonics ngspice's two answers agree on, which for
/// this circuit is not all of them: 5 of the 19 of the 100 mV sine are
/// not settled here, and 7 on the build of ngspice this repository's
/// checks run, where the model is within 0.416 dB at the other 12. A
/// sine with a harmonic that is not settled is not said to meet the
/// limit, so on either build it is not.
///
/// The bounds below are those figures with room for another build of
/// ngspice, and hold only that it is no further off than was found;
/// that it does not meet the limit from 100 mV is held as found too,
/// so that a change that brings it inside is seen.
///
/// And no cut parts its stages. Tried one at a time, 105 of 362 cuts
/// keep what it does to a small signal within 0.1 dB; put together they
/// part its thirty voltages into groups of 9, 3, 14, 2 and 2, a
/// thousandth of a decibel from the whole for a small signal, and
/// against ngspice that split is 9.7 dB off at 100 mV and has no answer
/// with the bass down: a cut that settles at rest does not when a valve
/// is driven to where it takes more, or gives way less. With a loud
/// sine required to come out as it does out of the whole, what is left
/// are the cuts that part each output valve's screen from the rest: 26,
/// 2 and 2.
#[tokio::test]
async fn the_tube_amplifier_is_held_whole_and_no_cut_parts_its_stages() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let amp = fixture("tube-amp");
    let found = bent(&runner, &directory, &amp).await;
    // It is advised eight steps and held at them it does not meet the
    // limit. Whoever checks it is told what sixteen bring within it,
    // and of what no stepping there is does, that it is outside, by
    // how much, and that the render is the exact one.
    let said = live::bent_said(&found, live::TONE, 8);
    eprintln!("{said}");
    assert!(
        said.contains("It does not meet the limit of 0.5 dB, which is ours, with")
            && said.contains("Stepping 16 times a sample (`--over 16`), ")
            && said.contains("Outside the limit of 0.5 dB at every stepping there is, with 1 V (")
            && said.contains("Render with ngspice is the exact one.")
            && said.contains("Live play is not to be taken for the circuit there"),
        "{said}"
    );
    // Held at the sixteen that are the most there is.
    let finer = bent_at(&runner, &directory, &amp, Some(16)).await;
    let said = live::bent_said(&finer, live::TONE, 16);
    eprintln!("{said}");
    assert!(
        said.contains("Outside the limit of 0.5 dB at every stepping there is, with 1 V (")
            && !said.contains("`--over"),
        "{said}"
    );
    assert_eq!(finer.len(), found.len());
    for (one, finer) in found.iter().zip(&finer) {
        eprintln!(
            "the tube amplifier at sixteen steps, {} V {} {}: the fundamental {:.3} dB, the \
             harmonics {:.3} dB, {} not settled, {}{}",
            finer.level,
            finer.control,
            finer.position,
            finer.fundamental,
            finer.harmonics,
            finer.unsettled,
            if finer.meets {
                "meets"
            } else {
                "does not meet"
            },
            if finer.why.is_empty() {
                String::new()
            } else {
                format!(": {}", finer.why)
            },
        );
        // What a check at eight says of sixteen is what a check at
        // sixteen finds: the same model against the same answers.
        if one.why == "over the limit" {
            let [more] = &one.more[..] else {
                panic!("{one:?}")
            };
            assert_eq!(more.over, 16);
            assert!(
                (more.fundamental - finer.fundamental).abs() < 1e-6
                    && (more.harmonics - finer.harmonics).abs() < 1e-6,
                "{more:?} {finer:?}"
            );
        } else {
            assert!(one.more.is_empty(), "{one:?}");
        }
        assert!(finer.more.is_empty(), "{finer:?}");
    }
    let at = |level: f64, control: &str, position: f64| {
        finer
            .iter()
            .find(|one| {
                (one.level - level).abs() < 1e-9
                    && one.control == control
                    && (one.position - position).abs() < 1e-9
            })
            .unwrap()
    };
    // At 100 mV as it stands it is within the limit for what ngspice
    // settled on, at sixteen.
    let stands = at(0.1, "", 0.0);
    assert!(
        stands.fundamental <= 0.05 && stands.harmonics <= 0.4,
        "{stands:?}"
    );
    // At 1 V and with the last knob full up it is not, and nothing
    // beyond sixteen is offered: that is what is said to be outside.
    for outside in [at(1.0, "", 0.0), at(0.1, "RV6", 1.0)] {
        assert!(
            outside.why == "over the limit"
                && outside.fundamental <= 0.2
                && outside.harmonics <= 4.5
                && outside.outside(16).is_some(),
            "{outside:?}"
        );
    }
    // With a knob at an end at 100 mV: ten of the twelve were within
    // the limit for what is judged, and two at eight.
    let ends = |all: &[live::Bent]| {
        all.iter()
            .filter(|one| !one.control.is_empty() && one.why != "over the limit")
            .count()
    };
    assert!(
        ends(&finer) >= 8 && ends(&finer) > ends(&found),
        "{} and {}",
        ends(&finer),
        ends(&found)
    );
    assert!(
        finer
            .iter()
            .filter(|one| !one.control.is_empty())
            .all(|one| one.fundamental <= 0.2 && one.harmonics <= 4.0),
        "{finer:?}"
    );
    for one in &found {
        eprintln!(
            "the tube amplifier, {} V {} {}: the fundamental {:.3} dB, the harmonics {:.3} dB \
             (harmonic {}, at {:.1} dB), ngspice from itself {:.4} dB, {} of {} judged and {} \
             not settled, {}",
            one.level,
            one.control,
            one.position,
            one.fundamental,
            one.harmonics,
            furthest(one).0,
            furthest(one).1,
            one.own,
            one.judged.iter().filter(|judged| **judged).count(),
            one.judged.len(),
            one.unsettled,
            if one.meets { "meets" } else { "does not meet" }
        );
    }
    assert_eq!(found.len(), 15);
    for one in &found {
        // ngspice agrees with itself on the fundamental of each,
        // within what it is taken to have settled.
        assert!(one.own <= live::AGREES, "{one:?}");
        assert_eq!(one.ngspice.len(), 19);
    }
    for one in found.iter().filter(|one| one.control.is_empty()) {
        let (fundamental, harmonics) = if one.level < 0.05 {
            (0.01, 0.1)
        } else if one.level < 0.5 {
            (0.2, 1.1)
        } else {
            (0.6, 8.0)
        };
        assert!(
            one.fundamental <= fundamental && one.harmonics <= harmonics,
            "{one:?}"
        );
        // At 10 mV it meets the limit, where ngspice has settled on
        // every harmonic; from 100 mV it does not, for what was judged
        // or for what ngspice did not settle on.
        if one.level < 0.05 {
            assert_eq!(one.meets, one.unsettled == 0, "{one:?}");
        } else {
            assert!(!one.meets, "{one:?}");
        }
    }
    // With a knob at an end, at 100 mV.
    assert!(
        found
            .iter()
            .filter(|one| !one.control.is_empty())
            .all(|one| one.fundamental <= 0.5 && one.harmonics <= 6.0),
        "{found:?}"
    );
    let (split, proposed) = live::proposed(&amp, Library::generic(), 48_000.0, 4).unwrap();
    eprintln!("the tube amplifier's cuts: {:?} {proposed:?}", split.cut);
    assert_eq!(proposed.before, [30]);
    assert!(proposed.tried > 300 && proposed.kept > 50, "{proposed:?}");
    assert!(
        proposed.after.iter().max() >= Some(&26),
        "a cut parts its stages now: {proposed:?}"
    );
}

/// A split is the circuit only as far as ngspice says, with the knobs
/// turned and with every harmonic it judges. Found on 29 December 2026.
///
/// The preamp's three triodes part into two groups, of 6 and 3
/// voltages, with two cuts at its second valve; held to ngspice as the
/// whole model is, the split one is within 0.245 dB at five positions
/// of each knob (the whole 0.064) and its fundamental of a sine within
/// 0.138 dB. Its harmonics are not: the eleventh of a 1 V sine, 36 dB
/// under the fundamental, is 2.367 dB from ngspice's, and the ninth
/// with its first knob full up 1.757 dB, where the whole model is
/// within 0.138 dB. So it is not a split that is played. It was one until
/// that day, when a harmonic was judged only to the fifth and those
/// were within 0.401 dB: what a cut does wrong, letting one side see
/// the other a step late, is in the high harmonics. At eight steps it
/// parts into 3, 3 and 3 and is 1.024 dB off.
///
/// The overdrive parts into 2, 4, 2 and 2 with four cuts found where
/// its knobs stand, 0.001 dB from the whole there; with the knobs
/// turned it is 0.599 dB from ngspice where the whole is 0.113, over
/// the limit, and is not played either.
///
/// A circuit whose stages hardly load each other is parted cleanly:
/// two JFET stages and two diode clippers in a row
/// (`fixtures/live/stages.json`, a circuit that the generator of
/// `any_circuit.rs` drew, kept as a file so that the command's and the
/// page's tests have a split that is played). Its ten voltages part
/// into groups of 1, 1, 3, 1, 2 and 2 stepping four times, and the
/// split model bends a sine within 0.001 dB at the fundamental and
/// 0.027 dB at a harmonic, where the whole one is within 0.046 dB.
#[tokio::test]
async fn a_split_is_held_to_ngspice_with_the_knobs_turned() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let sounds = daudio_server::sounds::Library::starter_only();
    let held = |circuit: Circuit, over: usize, cuts: Vec<daudio_live::Cut>| {
        let (runner, directory, sounds) = (&runner, &directory, &sounds);
        async move {
            let both = live::Both {
                whole: Library::generic(),
                playing: Library::generic(),
                cuts: &cuts,
            };
            let held = live::check(
                runner,
                both,
                sounds,
                &circuit,
                Path::new(directory.path()),
                &ProjectPath::root(),
                48_000.0,
                Some(over),
            )
            .await
            .unwrap();
            let bent = live::bent(
                runner,
                both,
                sounds,
                &circuit,
                Path::new(directory.path()),
                &ProjectPath::root(),
                48_000.0,
                Some(over),
            )
            .await
            .unwrap();
            (
                held.iter().map(|one| one.to_10k).fold(0.0_f64, f64::max),
                bent.iter()
                    .map(|one| one.fundamental)
                    .fold(0.0_f64, f64::max),
                bent.iter().map(|one| one.harmonics).fold(0.0_f64, f64::max),
            )
        }
    };
    let preamp = fixture("preamp");
    let (split, proposed) = live::proposed(&preamp, Library::generic(), 48_000.0, 4).unwrap();
    eprintln!("the preamp's cuts: {:?} {proposed:?}", split.cut);
    assert_eq!(
        (&proposed.before[..], &proposed.after[..]),
        (&[9][..], &[6, 3][..])
    );
    assert_eq!(split.cut.len(), 2);
    assert!(
        split.cut.iter().all(|cut| cut.contains("V2a")),
        "{:?}",
        split.cut
    );
    assert_eq!(split.model.blocks.len(), 2);
    let (small, fundamental, harmonics) = held(preamp, 4, proposed.cuts.clone()).await;
    eprintln!("the preamp split: {small:.3} dB, and bent {fundamental:.3} and {harmonics:.3} dB");
    assert!(small <= 0.3 && fundamental <= 0.2, "{small} {fundamental}");
    assert!(
        harmonics > 2.0 * live::BENT_LIMIT,
        "the preamp's split meets the limit now: {harmonics}"
    );

    let stages = fixture("stages");
    let (split, proposed) = live::proposed(&stages, Library::generic(), 48_000.0, 4).unwrap();
    eprintln!("the stages' cuts: {:?} {proposed:?}", split.cut);
    assert_eq!(proposed.before, [10]);
    assert_eq!(proposed.after, [1, 1, 3, 1, 2, 2]);
    let whole = held(stages.clone(), 4, Vec::new()).await;
    eprintln!(
        "the stages whole: {:.3} dB, and bent {:.3} and {:.3} dB",
        whole.0, whole.1, whole.2
    );
    let (small, fundamental, harmonics) = held(stages, 4, proposed.cuts.clone()).await;
    eprintln!("the stages split: {small:.3} dB, and bent {fundamental:.3} and {harmonics:.3} dB");
    assert!(
        small <= 0.05 && fundamental <= 0.01 && harmonics <= 0.1,
        "{small} {fundamental} {harmonics}"
    );

    let overdrive = fixture("overdrive");
    let (split, proposed) = live::proposed(&overdrive, Library::generic(), 48_000.0, 4).unwrap();
    eprintln!("the overdrive's cuts: {:?} {proposed:?}", split.cut);
    assert_eq!(proposed.before, [10]);
    assert!(
        proposed.after.len() > 1 && proposed.differs < 0.01,
        "{proposed:?}"
    );
    let (small, fundamental, harmonics) = held(overdrive, 4, proposed.cuts.clone()).await;
    eprintln!(
        "the overdrive split: {small:.3} dB, and bent {fundamental:.3} and {harmonics:.3} dB"
    );
    assert!(
        small > live::LIMIT,
        "the overdrive's split meets the limit now: {small}"
    );
}

/// The power amplifier against ngspice, whole: a small signal from
/// 20 Hz to 20 kHz, and a 1 kHz sine at three levels, the hottest of
/// which it clips. Each meets the limit the product states. It has
/// nodes that only transistors hold and was refused for them; its 61
/// devices are one group, and a second of its sound takes some twenty,
/// so that this is ten minutes of an optimised build and is run when
/// it is asked for. Found on 30 December 2026: 0.000 dB to 10 kHz and
/// 0.013 dB from there to 20 kHz; at 0.1, 1 and 10 V in, the
/// fundamental within 0.001 dB and every harmonic to 20 kHz within
/// 0.013 dB, with 30.39 % of distortion at 10 V where ngspice has
/// 30.39 %.
#[tokio::test]
#[ignore = "ten minutes of an optimised build: `cargo test --release -p daudio-server --test live -- --ignored`"]
async fn the_power_amplifier_is_within_the_limits_of_ngspice() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let circuit = fixture("power-amp");
    let held = live::check(
        &runner,
        Library::generic(),
        &daudio_server::sounds::Library::starter_only(),
        &circuit,
        Path::new(directory.path()),
        &ProjectPath::root(),
        48_000.0,
        None,
    )
    .await
    .unwrap_or_else(|said| panic!("{said:?}"));
    assert!(!held.is_empty());
    for one in &held {
        eprintln!(
            "the power amplifier, {} at {}: {:.3} dB to 10 kHz, {:.3} dB to 20 kHz",
            one.control, one.position, one.to_10k, one.to_20k
        );
        assert!(one.meets, "{one:?}");
    }
    let found = bent(&runner, &directory, &circuit).await;
    assert!(found.len() >= 3);
    for one in &found {
        eprintln!(
            "  {} V: {:.3} dB of the fundamental, {:.3} dB of the harmonics, distortion {:.3} % \
             and ngspice's {:.3} %",
            one.level,
            one.fundamental,
            one.harmonics,
            100.0 * one.thd_live,
            100.0 * one.thd_ngspice
        );
        assert!(one.meets, "{one:?}");
    }
    assert!(found[2].thd_ngspice > 0.02, "{:?}", found[2]);
}
