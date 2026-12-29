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
    // What it cannot play it says: the power amplifier has nodes that
    // only transistors hold, between one and the one stacked on it.
    let said = live::compile(
        &fixture("power-amp"),
        Library::generic(),
        48_000.0,
        None,
        None,
    )
    .unwrap_err();
    eprintln!("the power amplifier: {said:?}");
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("a node inside Q5 is held by nothing the live engine can solve for"),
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
/// places; the booster 0.002 and 0.233 dB (on 28 December: with its
/// bias resistor from the collector it rests in the middle of its swing
/// and clips at both ends, 55 % of distortion at 1 V where it had sat
/// saturated); the overdrive 0.002 and
/// 0.021 dB; the fuzz 0.014 and 0.139 dB; the preamp 0.001 and
/// 0.010 dB, with 46.468 % of distortion at 1 V where ngspice has
/// 46.482 %; the distortion 0.002 and 0.062 dB.
///
/// What is left is the two programs' arithmetic: ngspice chooses its
/// own steps and stops at its usual tolerances, and the two waveforms
/// are 35 to 75 dB apart. A harmonic more than 40 dB below the
/// fundamental is given and not judged (`live::FLOOR`).
const BENT: [(&str, f64, f64); 6] = [
    ("preamp", 0.01, 0.02),
    ("distortion", 0.01, 0.1),
    ("clipper", 0.01, 0.01),
    ("booster", 0.01, 0.3),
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
            .starts_with("GBW 3.00 MHz, SLEW 13.0 V/µs, AOL 100 dB"),
        "{}",
        said[0].0
    );
    assert!(
        said[1].0.starts_with("GBW 600 kHz, SLEW 300 mV/µs"),
        "{}",
        said[1].0
    );
    assert!(
        said[1]
            .1
            .contains("The record does not state, and ours are used for: AOL 100 dB, SWING"),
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
            live::bent_at(
                &runner,
                &library,
                &daudio_server::sounds::Library::starter_only(),
                circuit,
                Path::new(directory.path()),
                &ProjectPath::root(),
                48_000.0,
                Some(4),
                3000.0,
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
    // At 10 mV the fast one clips and the slow one has not the gain to:
    // it comes out clean, and more than 3 dB lower.
    let (a, b) = (&found[0][0], &found[1][0]);
    assert!(a.thd_ngspice > 0.15 && a.thd_live > 0.15, "{a:?}");
    assert!(b.thd_ngspice < 0.01 && b.thd_live < 0.01, "{b:?}");
    assert!(decibels(b.out_ngspice, a.out_ngspice) < -3.0);
    assert!(decibels(b.out_live, a.out_live) < -3.0);
    // At 100 mV and at 1 V both clip, and the slow one's fifth harmonic
    // is lower by its slew rate: by the same in both to half a decibel.
    for at in [1, 2] {
        let (a, b) = (&found[0][at], &found[1][at]);
        let theirs = b.ngspice[3] - a.ngspice[3];
        let ours = b.live[3] - a.live[3];
        assert!(theirs < -0.8 && ours < -0.8, "{theirs} {ours}");
        assert!((theirs - ours).abs() < 0.5, "{theirs} {ours}");
    }
    assert!(found[1][1].ngspice[3] - found[0][1].ngspice[3] < -3.0);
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

/// The tube amplifier whole against ngspice with a sine, found on
/// 29 December 2026 stepping eight times a sample, which is what is
/// advised for it now that the advice is judged by a sine too. At 10 mV
/// and at 100 mV, its knobs as they stand, it meets the limit: the
/// fundamental within 0.001 and 0.023 dB, the harmonics within 0.010
/// and 0.323 dB. At 1 V, with its output stage driven far past what it
/// gives, the fundamental is 0.420 dB off and a harmonic 1.455 dB, and
/// with a knob at an end at 100 mV as much as 0.106 and 0.819 dB (the
/// presence full up): it does not meet the limit there. The solver has
/// an answer for every step of these.
///
/// Most of what it was found to differ by on 27 December, stepping
/// four times as a small signal alone advised, was the stepping: 4.924
/// dB of a harmonic at 1 V and 2.968 dB with the presence full up, and
/// stepping twice 5.902 and 3.851 dB. What is left at eight is the
/// model's and its reason is not found: its fifth harmonic is under
/// ngspice's, by 1.03 dB at 1 V and by 0.30 dB at 100 mV. At four
/// steps the 100 mV figure was 0.098 dB, what folded back there making
/// up for it.
///
/// The 100 mV figure is 0.30 dB on one computer and 0.375 dB on
/// another with the same ngspice 47, and neither is the better: at
/// its usual tolerance ngspice's own fifth harmonic of this sine,
/// 22 dB under the fundamental, is 0.9 dB from what it gives with
/// `reltol` at 1e-6 (-22.53 dB and -21.63 dB, measured on 29 December),
/// and 0.4 dB from what it gives at four times the rate. So the
/// bound there is 0.45, where 0.2 stood, and what it holds is that the
/// model is as near ngspice as ngspice is to itself.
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
    for one in &found {
        eprintln!(
            "the tube amplifier, {} V {} {}: the fundamental {:.3} dB, the harmonics {:.3} dB, {}",
            one.level,
            one.control,
            one.position,
            one.fundamental,
            one.harmonics,
            if one.meets { "meets" } else { "does not meet" }
        );
    }
    assert_eq!(found.len(), 15);
    for one in found.iter().filter(|one| one.control.is_empty()) {
        let (fundamental, harmonics) = if one.level < 0.5 {
            (0.05, 0.45)
        } else {
            (0.5, 1.6)
        };
        assert!(
            one.fundamental <= fundamental && one.harmonics <= harmonics,
            "{one:?}"
        );
        assert_eq!(one.meets, one.level < 0.5, "{one:?}");
    }
    assert!(
        found
            .iter()
            .all(|one| one.fundamental <= 0.15 && one.harmonics <= 0.9 || one.level > 0.5),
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
/// turned. The preamp's three triodes part into two groups, of 6 and 3
/// voltages, with two cuts at its second valve; held to ngspice as the
/// whole model is, the split one is within 0.245 dB at five positions
/// of each knob (the whole 0.064) and bends a sine within 0.138 and
/// 0.401 dB (the whole 0.001 and 0.010): inside the limits, and a good
/// deal further from the circuit than the whole. The overdrive parts
/// into 2, 4, 2 and 2 with four cuts found where its knobs stand,
/// 0.001 dB from the whole there; with the knobs turned it is 0.599 dB
/// from ngspice where the whole is 0.113, over the limit, and so it is
/// not a split that is played. Found on 27 December 2026.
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
    assert!(small <= 0.3 && fundamental <= 0.2 && harmonics <= live::BENT_LIMIT);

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
