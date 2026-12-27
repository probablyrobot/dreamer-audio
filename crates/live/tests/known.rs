//! The live engine against circuits whose answers are worked out here
//! from their values.

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use daudio_live::{CAP, Compiled, Deck, Hints, Knob, Runtime, Taper, Wanted, compile, device::VT};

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
        over: 1,
        output: "out".to_owned(),
        knobs,
    }
}

/// The same, stepping some times a sample.
fn stepping(over: usize) -> Wanted {
    Wanted {
        over,
        ..wanted(vec![])
    }
}

/// What a model gives for an input held still, once it has settled.
fn held(runtime: &mut Runtime, volts: f64) -> f64 {
    let input = vec![volts; 4800];
    let mut output = vec![0.0; 4800];
    runtime.process(&input, &mut output);
    output[4799]
}

/// The root of `f` between two ends it has different signs at.
fn root(f: impl Fn(f64) -> f64, mut low: f64, mut high: f64) -> f64 {
    for _ in 0..200 {
        let middle = f64::midpoint(low, high);
        if (f(middle) > 0.0) == (f(high) > 0.0) {
            high = middle;
        } else {
            low = middle;
        }
    }
    f64::midpoint(low, high)
}

/// How large the part of a signal at one frequency is.
fn part_at(signal: &[f64], frequency: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, y) in signal.iter().enumerate() {
        let angle = TAU * frequency * n as f64 / RATE;
        re += y * angle.cos();
        im += y * angle.sin();
    }
    2.0 * re.hypot(im) / signal.len() as f64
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

/// A resistor and a diode to ground, with nothing that holds charge:
/// the voltage across the diode is where the current through the
/// resistor is the diode's own, I = IS (exp(V / (N VT)) - 1), with the
/// 1 pS SPICE puts across every junction.
#[test]
fn a_diode_takes_the_current_its_equation_gives() {
    let text = "V_in in 0 DC 0 AC 1\nR1 in out 1e4\nD1 out 0 DA\n.model DA D(IS=2.5n N=1.75)\n";
    let model = compile(&deck(text, &[]), &wanted(vec![])).unwrap();
    assert_eq!((model.states, model.ports()), (0, 1));
    let mut runtime = Runtime::new(model);
    assert!(runtime.rested());
    for volts in [-5.0, -0.2, 0.0, 0.1, 0.5, 1.0, 3.0, 9.0] {
        let expected = root(
            |v| v + 1e4 * (2.5e-9 * ((v / (1.75 * VT)).exp() - 1.0) + 1e-12 * v) - volts,
            -10.0,
            2.0,
        );
        let got = held(&mut runtime, volts);
        assert!(
            (got - expected).abs() < 2e-6,
            "{volts} V in: {got} and not {expected}"
        );
    }
    // The solver went a few steps a sample and always had an answer.
    let solved = runtime.solved();
    assert_eq!(solved.held, 0);
    assert!(solved.worst < CAP, "{solved:?}");
    assert!(solved.iterations < solved.steps, "{solved:?}");
}

/// The same diode with its series resistance and its capacitance: at
/// rest the resistance is one more in series, and a fast edge is held
/// back by the capacitance, as a resistor and a capacitor hold one.
#[test]
fn a_diodes_resistance_and_capacitance_are_the_circuits() {
    let text = "V_in in 0 DC 0 AC 1\nR1 in out 1e4\nD1 out 0 DA\n\
                .model DA D(IS=2.5n N=1.75 RS=50 CJO=1u)\n";
    let model = compile(&deck(text, &[]), &wanted(vec![])).unwrap();
    // Its capacitance is the junction's own, and no state of the
    // circuit's.
    assert_eq!((model.states, model.ports()), (0, 1));
    let mut runtime = Runtime::new(model);
    let expected = root(
        |i| (5.0 - i * 10_050.0) - 1.75 * VT * (i / 2.5e-9 + 1.0).ln(),
        0.0,
        1e-3,
    );
    let got = held(&mut runtime, 5.0);
    assert!(
        ((5.0 - got) / 1e4 - expected).abs() < 1e-9,
        "{got}: {} A and not {expected}",
        (5.0 - got) / 1e4
    );
    // Below its knee it is a microfarad behind ten kilohms: 10 ms. A
    // step of 0.1 V is at 0.1 (1 - 1/e) after that long.
    let mut runtime = Runtime::new(runtime.model().clone());
    let input = vec![0.1; 480];
    let mut output = vec![0.0; 480];
    runtime.process(&input, &mut output);
    let expected = 0.1 * (1.0 - (-1.0_f64).exp());
    assert!(
        (output[479] - expected).abs() < 0.002,
        "{} and not {expected}",
        output[479]
    );
}

/// A diode with a breakdown voltage holds it: SPICE has the current
/// given for that voltage flow at it, so 5.1 V and 5 mA through a
/// kilohm is 10.1 V in.
#[test]
fn a_zener_breaks_down_at_its_voltage() {
    let text = "V_in in 0 DC 0 AC 1\nR1 in out 1e3\nD1 0 out DZ\n\
                .model DZ D(IS=1n N=1.2 BV=5.1 IBV=5m)\n";
    let mut runtime = Runtime::new(compile(&deck(text, &[]), &wanted(vec![])).unwrap());
    let got = held(&mut runtime, 10.1);
    assert!((got - 5.1).abs() < 0.002, "{got}");
    // Well below it, next to nothing flows; the other way it is a diode.
    let got = held(&mut runtime, 3.0);
    assert!((got - 3.0).abs() < 1e-4, "{got}");
    // 1.2 VT ln(4.5 mA / 1 nA) is 0.476 V.
    let got = held(&mut runtime, -5.0);
    assert!((got + 0.476).abs() < 0.002, "{got}");
}

/// A transistor with its base fed through a resistor: the base current
/// is what the resistor lets through, the collector's is BF times it,
/// and the base sits where the junction carries that:
/// IB = (9 - VBE) / RB, IC = BF IB, IC = IS (exp(VBE / VT) - 1).
#[test]
fn a_transistor_amplifies_its_base_current() {
    let text = "V_in in 0 DC 0 AC 1\nV_9V vcc 0 DC 9\nRB vcc b 1e6\nRC vcc out 4.7e3\n\
                Q1 out b 0 QA\nRIN in 0 1e3\n.model QA NPN(IS=1e-14 BF=200 BR=2)\n";
    let model = compile(&deck(text, &[]), &wanted(vec![])).unwrap();
    let mut runtime = Runtime::new(model);
    assert!(runtime.rested());
    let vbe = root(
        |vbe| 200.0 * (9.0 - vbe) / 1e6 - 1e-14 * ((vbe / VT).exp() - 1.0),
        0.3,
        0.9,
    );
    let expected = 9.0 - 4.7e3 * 200.0 * (9.0 - vbe) / 1e6;
    let got = held(&mut runtime, 0.0);
    // The reverse current of the other junction and SPICE's picosiemens
    // are in the model and not in the sum: a few microvolts.
    assert!((got - expected).abs() < 1e-4, "{got} and not {expected}");
    assert!((runtime.voltages()[0] - vbe).abs() < 1e-5);

    // A PNP the other way up is the same picture upside down.
    let text = "V_in in 0 DC 0 AC 1\nV_9V vcc 0 DC 9\nRB 0 b 1e6\nRC 0 out 4.7e3\n\
                Q1 out b vcc QA\nRIN in 0 1e3\n.model QA PNP(IS=1e-14 BF=200 BR=2)\n";
    let mut runtime = Runtime::new(compile(&deck(text, &[]), &wanted(vec![])).unwrap());
    let got = held(&mut runtime, 0.0);
    assert!(
        (got - (9.0 - expected)).abs() < 1e-4,
        "{got} and not {}",
        9.0 - expected
    );
}

/// A JFET that biases itself: its gate at ground and a resistor under
/// its source, so VGS = -ID RS and ID = BETA (VGS - VTO)^2. With
/// VTO = -2 V, BETA = 1 mA/V^2 and RS = 1 kilohm that is ID = 1 mA
/// exactly, and the drain is 9 - 3.3 V.
#[test]
fn a_jfet_biases_itself() {
    let text = "V_in in 0 DC 0 AC 1\nV_9V vdd 0 DC 9\nRG in g 1e3\nRD vdd out 3.3e3\nRS s 0 1e3\n\
                J1 out g s JA\n.model JA NJF(VTO=-2 BETA=1m)\n";
    let mut runtime = Runtime::new(compile(&deck(text, &[]), &wanted(vec![])).unwrap());
    assert!(runtime.rested());
    let got = held(&mut runtime, 0.0);
    assert!((got - 5.7).abs() < 1e-5, "{got}");
    // Its gate 0.1 V up: ID (1 + ...) from the same two lines.
    let id = root(
        |id| 1e-3 * (0.1 - id * 1e3 + 2.0_f64).powi(2) - id,
        0.0,
        2e-3,
    );
    let got = held(&mut runtime, 0.1);
    assert!((got - (9.0 - 3.3e3 * id)).abs() < 1e-5, "{got}");
}

/// An op-amp whose model is parts the engine plays is those parts: a
/// follower follows to within its gain, and stops short of each supply
/// where its model's clamps stop it, 1.9 V less the diode's own
/// voltage.
#[test]
fn an_op_amp_of_its_own_model_stops_at_its_supplies() {
    let text = "V_in in 0 DC 0 AC 1\nV_9V vcc 0 DC 9\nRL out 0 1e4\nX_U1 in out vcc 0 out OPAMP\n\
                .subckt OPAMP inp inn vp vn out\nRid inp inn 5Meg\nBmid mid 0 V=(V(vp)+V(vn))/2\n\
                G1 mid x inp inn 1m\nRp x mid 100Meg\nCp x mid 53p\nVhi vp chi 1.9\nDhi x chi DC\n\
                Vlo clo vn 1.9\nDlo clo x DC\nE1 xo 0 x 0 1\nRo xo out 60\n.ends OPAMP\n\
                .model DC D(IS=1n N=1 RS=1 CJO=1p)\n";
    let read = deck(text, &["X_U1"]);
    assert!(read.ideal.is_empty() && read.refused.is_empty(), "{read:?}");
    let model = compile(&read, &wanted(vec![])).unwrap();
    assert_eq!(model.devices.len(), 2);
    let mut runtime = Runtime::new(model);
    assert!(runtime.rested());
    let got = held(&mut runtime, 4.0);
    // A gain of 100 000 and 60 ohms into ten kilohms: 4 V less 40 uV
    // and a little.
    assert!((got - 4.0).abs() < 1e-4, "{got}");
    let high = held(&mut runtime, 12.0);
    assert!((7.1..7.75).contains(&high), "{high}");
    let low = held(&mut runtime, -3.0);
    assert!((1.25..1.9).contains(&low), "{low}");
    // The same named an op-amp with no model to read is ideal, and the
    // deck says so.
    let bare = "V_in in 0 DC 0 AC 1\nRL out 0 1e4\nX_U1 in out vcc 0 out OPAMP\nV_9V vcc 0 DC 9\n";
    let read = deck(bare, &["X_U1"]);
    assert_eq!(read.ideal.len(), 1);
    assert!(
        read.ideal[0].1.contains("is not in the netlist"),
        "{read:?}"
    );
    let mut runtime = Runtime::new(compile(&read, &wanted(vec![])).unwrap());
    assert!((held(&mut runtime, 12.0) - 12.0).abs() < 1e-9);
}

/// Two clippers with a source that follows the first between them: the
/// second's diode does nothing to the first's, so they are solved one
/// after the other; with a resistor between them instead, together.
#[test]
fn devices_that_do_not_move_each_other_are_solved_apart() {
    let apart = "V_in in 0 DC 0 AC 1\nR1 in a 1e4\nD1 a 0 DA\nE1 b 0 a 0 2\nR2 b out 1e4\nD2 out 0 DA\n\
                 .model DA D(IS=2.5n N=1.75)\n";
    let model = compile(&deck(apart, &[]), &wanted(vec![])).unwrap();
    assert_eq!(model.blocks, [vec![0], vec![1]]);
    let mut runtime = Runtime::new(model);
    let first = root(
        |v| v + 1e4 * (2.5e-9 * ((v / (1.75 * VT)).exp() - 1.0) + 1e-12 * v) - 3.0,
        0.0,
        2.0,
    );
    let second = root(
        |v| v + 1e4 * (2.5e-9 * ((v / (1.75 * VT)).exp() - 1.0) + 1e-12 * v) - 2.0 * first,
        0.0,
        2.0,
    );
    let got = held(&mut runtime, 3.0);
    assert!((got - second).abs() < 2e-6, "{got} and not {second}");
    let together = apart.replace("E1 b 0 a 0 2", "R3 a b 1e3");
    let model = compile(&deck(&together, &[]), &wanted(vec![])).unwrap();
    assert_eq!(model.blocks, [vec![0, 1]]);
}

/// A clipper bends a sine into one with harmonics above half the rate,
/// which come back down as tones that are not in the circuit's sound.
/// Stepping eight times a sample keeps them out: the 9th harmonic of
/// 5 kHz is 45 kHz, which at 48 kHz comes back at 3 kHz.
#[test]
fn stepping_more_often_keeps_out_what_folds_back() {
    let text = "V_in in 0 DC 0 AC 1\nR1 in out 1e3\nD1 out 0 DA\nD2 0 out DA\n.model DA D(IS=2.5n N=1.75)\n";
    let folded = |over: usize| {
        let mut runtime = Runtime::new(compile(&deck(text, &[]), &stepping(over)).unwrap());
        let input: Vec<f64> = (0..9600)
            .map(|n| 5.0 * (TAU * 5000.0 * n as f64 / RATE).sin())
            .collect();
        let mut output = vec![0.0; 9600];
        runtime.process(&input, &mut output);
        (
            part_at(&output[4800..], 3000.0),
            part_at(&output[4800..], 5000.0),
            runtime.delay(),
        )
    };
    let (once, sound, none) = folded(1);
    let (eight, same, late) = folded(8);
    assert_eq!((none, late), (0, 39));
    // The sound itself is the same to a part in a hundred.
    assert!((sound - same).abs() < 0.01 * sound, "{sound} and {same}");
    assert!(once > 1e-3, "{once}");
    assert!(eight < once / 100.0, "{eight} against {once}");
}

/// What a model does to a small sine is what it does when one is
/// played, with devices in it too: a transistor's gain about its rest.
#[test]
fn the_response_about_rest_is_what_a_small_sine_gets() {
    let text = "V_in in 0 DC 0 AC 1\nV_9V vcc 0 DC 9\nC1 in b 1e-7\nRB out b 2.2e6\nRC vcc out 1e4\n\
                Q1 out b 0 QA\n.model QA NPN(IS=2e-14 BF=450 VAF=100 RB=120 CJE=11p CJC=4p TF=450p)\n";
    for over in [1, 2] {
        let model = compile(&deck(text, &[]), &stepping(over)).unwrap();
        let mut runtime = Runtime::new(model);
        let (said, _) = runtime.response(1000.0);
        let count = 9600;
        let input: Vec<f64> = (0..count)
            .map(|n| 1e-4 * (TAU * 1000.0 * n as f64 / RATE).sin())
            .collect();
        let mut output = vec![0.0; count];
        runtime.process(&input, &mut output);
        let got = part_at(&output[count / 2..], 1000.0) / 1e-4;
        assert!(got > 50.0, "{got}");
        assert!((got - said).abs() < 0.005 * said, "{got} and said {said}");
    }
}

/// What cannot be compiled is said by name.
#[test]
fn what_cannot_be_compiled_is_said() {
    let mosfet = "V_in in 0 DC 0 AC 1\nR1 in out 1e4\nM1 out in 0 0 MN\n";
    let said = compile(&deck(mosfet, &[]), &wanted(vec![])).unwrap_err();
    assert_eq!(
        said,
        ["m1 is a MOSFET: the live engine does not play one yet"]
    );
    // A device whose model is not there, or is another kind's.
    let diode = "V_in in 0 DC 0 AC 1\nR1 in out 1e4\nD1 out 0 D_SIGNAL\n";
    let said = compile(&deck(diode, &[]), &wanted(vec![])).unwrap_err();
    assert_eq!(said, ["d1's model d_signal is not in the netlist"]);
    let other = format!("{diode}.model D_SIGNAL NPN(IS=1f)\n");
    let said = compile(&deck(&other, &[]), &wanted(vec![])).unwrap_err();
    assert_eq!(said, ["d1 is a diode, and its model is a `npn`"]);
    // A subcircuit with a part the engine does not play is refused by
    // that part, unless it is an op-amp, which is then ideal.
    let tube = "V_in in 0 DC 0 AC 1\nR1 in out 1e4\nX1 out in 0 TUBE\n\
                .subckt TUBE p g k\nB1 p k I=V(g,k)*V(g,k)\n.ends\n";
    let said = compile(&deck(tube, &[]), &wanted(vec![])).unwrap_err();
    assert!(
        said[0].starts_with("x1 is a subcircuit: x1.b1 of its model tube is a source set by"),
        "{said:?}"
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
    let text = format!(
        "{text}D1 out 0 DA\nQ1 in out 0 QA\nJ1 in out 0 JA\n.model DA D(IS=1n RS=2 CJO=3p BV=6)\n\
         .model QA PNP(IS=1f BF=90 RB=10 CJE=5p)\n.model JA NJF(VTO=-1 BETA=1m)\n"
    );
    let model = compile(&deck(&text, &[]), &stepping(4).with(knobs)).unwrap();
    assert_eq!((model.devices.len(), model.ports(), model.over), (3, 5, 4));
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

/// A junction holds less the further it is reversed. A diode of 10 nF
/// at no voltage (VJ 0.5 V, M 0.33) behind 100 kOhm is a low-pass: at
/// no voltage its corner is 1 / (2 pi 100k 10n), 159 Hz; held 5 V in
/// reverse its capacitance is 10 nF over 11 to the power 0.33, 4.53 nF,
/// and the corner 351 Hz. At its corner a low-pass gives 0.7071, both
/// to a small signal as the model works it out and to a sine that is
/// played, a millivolt, which moves the capacitance by nothing that
/// shows.
#[test]
fn a_junctions_capacitance_falls_as_it_is_reversed() {
    for (bias, corner) in [
        (0.0, 1.0 / (TAU * 1e5 * 10e-9)),
        (5.0, 1.0 / (TAU * 1e5 * 10e-9 / 11.0_f64.powf(0.33))),
    ] {
        let text = format!(
            "V_in in 0 DC 0 AC 1\nR1 in out 1e5\nD1 out k DA\nV_k k 0 DC {bias}\n\
             .model DA D(IS=1e-15 CJO=10n VJ=0.5 M=0.33)\n"
        );
        let model = compile(&deck(&text, &[]), &wanted(vec![])).unwrap();
        // Its charge is the junction's own to hold: no state of the
        // circuit's.
        assert_eq!((model.states, model.ports()), (0, 1));
        let mut runtime = Runtime::new(model);
        assert!(runtime.rested());
        let (gain, _) = runtime.response(corner);
        assert!((gain - 0.5_f64.sqrt()).abs() < 2e-3, "{bias} V: {gain}");
        let count = 48_000;
        let input: Vec<f64> = (0..count)
            .map(|n| 1e-3 * (TAU * corner * n as f64 / RATE).sin())
            .collect();
        let mut output = vec![0.0; count];
        runtime.process(&input, &mut output);
        let played = part_at(&output[count / 2..], corner) / part_at(&input[count / 2..], corner);
        assert!((played - 0.5_f64.sqrt()).abs() < 2e-3, "{bias} V: {played}");
    }
}
