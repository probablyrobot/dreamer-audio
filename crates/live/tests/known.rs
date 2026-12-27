//! The live engine against circuits whose answers are worked out here
//! from their values.

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use daudio_live::{Compiled, Deck, Hints, Knob, Runtime, Taper, Wanted, compile};

const RATE: f64 = 48_000.0;

fn deck(text: &str, opamps: &[&'static str]) -> Deck {
    Deck::read(
        text,
        &Hints {
            input: "V_in",
            opamps: opamps.iter().copied().collect::<BTreeSet<_>>(),
        },
    )
}

fn wanted(knobs: Vec<Knob>) -> Wanted {
    Wanted {
        rate: RATE,
        output: "out".to_owned(),
        knobs,
    }
}

fn pot(name: &str, ohms: f64, taper: Taper, at: f64) -> Knob {
    Knob::Pot {
        name: name.to_owned(),
        lo: format!("{name}_lo"),
        hi: format!("{name}_hi"),
        ohms,
        taper,
        end: 1.0,
        base: 81.0,
        at,
    }
}

/// A sine through the runtime, and how large it comes out once it has
/// settled: the root of the mean square of its last cycles, times the
/// root of two.
fn played(runtime: &mut Runtime, frequency: f64) -> f64 {
    let count = 48_000;
    let input: Vec<f64> = (0..count)
        .map(|n| (TAU * frequency * n as f64 / RATE).sin())
        .collect();
    let mut output = vec![0.0; count];
    runtime.process(&input, &mut output);
    let tail = &output[count / 2..];
    let mean = tail.iter().sum::<f64>() / tail.len() as f64;
    (2.0 * tail.iter().map(|y| (y - mean).powi(2)).sum::<f64>() / tail.len() as f64).sqrt()
}

/// A resistor and a capacitor: the corner is 1/(2 pi R C), and the
/// model is that with the frequency warped as the trapezoidal rule
/// warps it: tan(pi f / rate) rate / pi in place of f.
#[test]
fn a_resistor_and_a_capacitor_are_a_low_pass_at_their_corner() {
    let text = "* rc\nV_in in 0 DC 0 AC 1\nR1 in out 1e4\nC1 out 0 1e-8\n";
    let model = compile(&deck(text, &[]), &wanted(vec![])).unwrap();
    assert_eq!((model.states, model.variables), (1, 0));
    let mut runtime = Runtime::new(model);
    // 1/(2 pi 10k 10n) = 1591.5 Hz.
    let corner = 1.0 / (TAU * 1e4 * 1e-8);
    for frequency in [100.0, 1000.0, corner, 5000.0, 15_000.0] {
        let warped = (std::f64::consts::PI * frequency / RATE).tan() * RATE / std::f64::consts::PI;
        let exact = 1.0 / (1.0 + (warped / corner).powi(2)).sqrt();
        let (gain, _) = runtime.response(frequency);
        assert!(
            (gain - exact).abs() < 1e-9,
            "{frequency}: {gain} and {exact}"
        );
        // What is played is what the model's own arithmetic says.
        let heard = played(&mut runtime, frequency);
        assert!(
            (heard - exact).abs() < 2e-4,
            "{frequency}: {heard} and {exact}"
        );
        // And the circuit itself, unwarped, is near it under 5 kHz: the
        // warp at 5 kHz and 48 kHz is 3.7 % of the frequency.
        let ideal = 1.0 / (1.0 + (frequency / corner).powi(2)).sqrt();
        if frequency <= 5000.0 {
            assert!(
                (gain - ideal).abs() < 0.035,
                "{frequency}: {gain} and {ideal}"
            );
        }
    }
}

/// A potentiometer as a divider: the output is the share of the track
/// under the wiper, by its taper, at every position, and the update the
/// runtime makes is the same as compiling the circuit at that position.
#[test]
fn a_potentiometer_divides_by_its_taper_and_the_update_is_the_circuit_compiled_there() {
    let at = |lo: f64, hi: f64| {
        format!(
            "* divider\nV_in in 0 DC 0 AC 1\nRV1_lo 0 out {lo}\nRV1_hi out in {hi}\nC1 out 0 1e-9\nR1 out 0 1e6\n"
        )
    };
    for taper in [Taper::Linear, Taper::Logarithmic, Taper::ReverseLogarithmic] {
        let knob = pot("RV1", 1e5, taper, 0.5);
        let model = compile(&deck(&at(5e4, 5e4), &[]), &wanted(vec![knob])).unwrap();
        assert_eq!((model.states, model.variables), (1, 2));
        let mut runtime = Runtime::new(model);
        for turn in [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0] {
            runtime.set(0, turn);
            runtime.settle();
            let along = match taper {
                Taper::Linear => turn,
                Taper::Logarithmic => (81f64.powf(turn) - 1.0) / 80.0,
                Taper::ReverseLogarithmic => 1.0 - (81f64.powf(1.0 - turn) - 1.0) / 80.0,
            };
            // A logarithmic track has a tenth of itself at half way.
            if taper == Taper::Logarithmic && turn == 0.5 {
                assert!((along - 0.1).abs() < 1e-12);
            }
            let (lo, hi) = (along * 1e5 + 1.0, (1.0 - along) * 1e5 + 1.0);
            // At 20 Hz the capacitor is nothing: the divider, loaded by
            // the megohm.
            let under = 1.0 / (1.0 / lo + 1e-6);
            let exact = under / (under + hi);
            let (gain, _) = runtime.response(20.0);
            // The nanofarad is 8 megohms at 20 Hz against 25 kilohms at
            // the most: it takes five millionths off, and no more.
            assert!(
                (gain - exact).abs() < 1e-5,
                "{taper:?} at {turn}: {gain} and {exact}"
            );
            // The same circuit compiled with the resistances written in.
            let fixed = compile(&deck(&at(lo, hi), &[]), &wanted(vec![])).unwrap();
            let direct = Runtime::new(fixed);
            for frequency in [20.0, 1000.0, 10_000.0] {
                let (a, pa) = runtime.response(frequency);
                let (b, pb) = direct.response(frequency);
                assert!(
                    (a - b).abs() < 1e-9 * b.max(1e-3) + 1e-12 && (pa - pb).abs() < 1e-7,
                    "{taper:?} at {turn}, {frequency} Hz: {a} {pa} and {b} {pb}"
                );
            }
        }
        assert_eq!(runtime.refused(), 0);
    }
}

/// An inverting amplifier with an ideal op-amp: the gain is -R2/R1,
/// and with a capacitor across R2 it falls from 1/(2 pi R2 C).
#[test]
fn an_ideal_op_amp_holds_its_inputs_together() {
    let text = "* inverting\nV_in in 0 DC 0 AC 1\nV_9V vcc 0 DC 9e0\nR1 in m 1e4\nR2 m out 4.7e4\n\
                C1 m out 1e-9\nR3 vcc p 1e4\nR4 p 0 1e4\nX_U1 p m vcc 0 out OPAMP_AUDIO\n";
    let model = compile(&deck(text, &["X_U1"]), &wanted(vec![])).unwrap();
    let mut runtime = Runtime::new(model);
    let (gain, phase) = runtime.response(100.0);
    // -4.7, less a hair for the capacitor: 100 Hz against 3386 Hz.
    let corner = 1.0 / (TAU * 4.7e4 * 1e-9);
    let exact = 4.7 / (1.0 + (100.0 / corner).powi(2)).sqrt();
    assert!((gain - exact).abs() < 1e-4, "{gain} and {exact}");
    assert!((phase.abs() - std::f64::consts::PI).abs() < 0.05, "{phase}");
    // At rest the input is at nothing and the other input at half the
    // supply, 4.5 V: the output stands at 4.5 (1 + 4.7) = 25.65 V. An
    // ideal op-amp has no rails to stop at; the runtime starts there.
    assert!(runtime.rest());
    let mut output = [0.0; 8];
    runtime.process(&[0.0; 8], &mut output);
    for y in output {
        assert!((y - 25.65).abs() < 1e-9, "{y}");
    }
}

/// A switch that shorts a resistor: closed, the divider is one of two
/// equal resistors; open, of one against two.
#[test]
fn a_switch_is_thrown_while_it_plays() {
    let text = "* switch\nV_in in 0 DC 0 AC 1\nR1 in out 1e4\nR2 out a 1e4\nR3 a 0 1e4\nS1 a 0 1e9\nC1 out 0 1e-10\n"
        .replace("S1 a 0", "RS1 a 0");
    let knob = Knob::Switch {
        name: "S1".to_owned(),
        contacts: vec![("RS1".to_owned(), 1)],
        positions: 2,
        closed: 0.01,
        open: 1e9,
        at: 0,
    };
    let model = compile(&deck(&text, &[]), &wanted(vec![knob])).unwrap();
    let mut runtime = Runtime::new(model);
    let (open, _) = runtime.response(20.0);
    assert!((open - 2.0 / 3.0).abs() < 1e-4, "{open}");
    runtime.set(0, 1.0);
    let mut output = [0.0; 64];
    runtime.process(&[0.0; 64], &mut output);
    let (closed, _) = runtime.response(20.0);
    assert!((closed - 0.5).abs() < 1e-4, "{closed}");
    assert_eq!(runtime.refused(), 0);
}

/// A knob that is turned is followed, not jumped to: no step in the
/// output larger than the turn spread over its time constant allows.
#[test]
fn a_turn_is_followed_smoothly() {
    let text =
        "* divider\nV_in in 0 DC 0 AC 1\nRV1_lo 0 out 5e4\nRV1_hi out in 5e4\nC1 out 0 1e-10\n";
    let model = compile(
        &deck(text, &[]),
        &wanted(vec![pot("RV1", 1e5, Taper::Linear, 0.0)]),
    )
    .unwrap();
    let mut runtime = Runtime::new(model);
    runtime.set(0, 1.0);
    // A steady volt in: the output is where the wiper is.
    let input = vec![1.0; 9600];
    let mut output = vec![0.0; 9600];
    runtime.process(&input, &mut output);
    let largest = output
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f64::max);
    // 64 samples of a 20 ms time constant are 6.5 % of what is left.
    assert!(largest < 0.07, "{largest}");
    // After a fifth of a second, ten time constants, it is there.
    assert!((output[9599] - 1.0).abs() < 1e-3, "{}", output[9599]);
    assert!((runtime.position(0).unwrap() - 1.0).abs() < 1e-3);
}

/// What cannot be compiled is said by name.
#[test]
fn what_cannot_be_compiled_is_said() {
    let diode = "V_in in 0 DC 0 AC 1\nR1 in out 1e4\nD1 out 0 D_SIGNAL\n";
    let said = compile(&deck(diode, &[]), &wanted(vec![])).unwrap_err();
    assert_eq!(
        said,
        ["d1 is a diode: the live engine plays linear circuits only so far"]
    );
    // An op-amp with nothing from its output to its input.
    let open = "V_in in 0 DC 0 AC 1\nR1 in m 1e4\nR2 out 0 1e4\nX_U1 0 m vcc 0 out OPAMP\nV_9V vcc 0 DC 9\n";
    let said = compile(&deck(open, &["X_U1"]), &wanted(vec![])).unwrap_err();
    assert!(said[0].contains("op-amp with no feedback"), "{said:?}");
    let none = compile(
        &deck("V_in in 0 DC 0\nR1 in a 1e3\nR2 a 0 1e3\n", &[]),
        &wanted(vec![]),
    )
    .unwrap_err();
    assert_eq!(none, ["the output's node out is not in the netlist"]);
    let knob = compile(
        &deck("V_in in 0 DC 0\nR1 in out 1e3\nR2 out 0 1e3\n", &[]),
        &wanted(vec![pot("RV9", 1e4, Taper::Linear, 0.5)]),
    )
    .unwrap_err();
    assert!(
        knob[0].contains("RV9 is made of RV9_lo, which is not a resistance of the netlist"),
        "{knob:?}"
    );
}

/// A model goes to bytes and back the same, the same bytes each time,
/// and bytes that are not a model are refused.
#[test]
fn a_model_is_its_bytes() {
    let text = "* divider\nV_in in 0 DC 0 AC 1\nRV1_lo 0 out 5e4\nRV1_hi out in 5e4\nC1 out 0 1e-9\nRS1 out 0 1e9\n";
    let knobs = vec![
        pot("RV1", 1e5, Taper::Logarithmic, 0.3),
        Knob::Switch {
            name: "S1".to_owned(),
            contacts: vec![("RS1".to_owned(), 1)],
            positions: 2,
            closed: 0.01,
            open: 1e9,
            at: 0,
        },
    ];
    let model = compile(&deck(text, &[]), &wanted(knobs)).unwrap();
    let bytes = model.to_bytes();
    assert_eq!(bytes, model.to_bytes());
    assert_eq!(Compiled::from_bytes(&bytes).unwrap(), model);
    assert!(Compiled::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    let mut more = bytes.clone();
    more.push(0);
    assert_eq!(
        Compiled::from_bytes(&more),
        Err("there are bytes after the model")
    );
    let mut other = bytes.clone();
    other[0] = b'X';
    assert!(Compiled::from_bytes(&other).is_err());
    assert!(Compiled::from_bytes(b"").is_err());
    // A number that is not one.
    let mut bad = bytes;
    bad[8..16].copy_from_slice(&f64::NAN.to_le_bytes());
    assert!(Compiled::from_bytes(&bad).is_err());
}
