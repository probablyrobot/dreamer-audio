//! The live engine against circuits whose answers are worked out here
//! from their values.

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use daudio_live::{
    CAP, Compiled, Cut, Deck, Hints, Knob, Runtime, Taper, Wanted, compile, device::VT, propose,
};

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

/// A model that compiles is one whoever plays takes. The limits an
/// engine holds a model's bytes to were said when a circuit was
/// compiled only for its matrices and the number of its controls; a
/// control whose name is longer than a count in a model goes to
/// compiled, and was refused by the engine it was handed to, as "larger
/// than a model is".
#[test]
fn a_model_that_compiles_is_one_an_engine_takes() {
    let divider = |name: &str| {
        let text = format!(
            "* divider\nV_in in 0 DC 0 AC 1\n{name}_lo 0 out 5e4\n{name}_hi out in 5e4\nC1 out 0 1e-9\n"
        );
        compile(
            &deck(&text, &[]),
            &wanted(vec![pot(name, 1e5, Taper::Linear, 0.5)]),
        )
    };
    let long = format!("RV{}", "1".repeat(4094));
    let model = divider(&long).unwrap();
    assert_eq!(Compiled::from_bytes(&model.to_bytes()).as_ref(), Ok(&model));
    let longer = format!("RV{}", "1".repeat(4095));
    assert_eq!(
        divider(&longer).unwrap_err(),
        [
            "the circuit makes a live model that nothing would play: a count in it is over \
             the 4096 a model's goes to, which is a limit of ours"
        ]
    );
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

/// Two diodes in series, of different kinds, and one the other way
/// across both: a clipper that clips at two junctions one way and at
/// one the other. The node between the two is held by diodes only, and
/// the engine holds it by splitting each junction (`device::HELD`): the
/// circuit is the same. The one current goes through both, so the
/// output is where the resistor's current is each diode's own at its
/// share of the voltage, and the node between them is where the two
/// currents are one.
#[test]
fn two_diodes_in_series_share_one_current() {
    let text = "V_in in 0 DC 0 AC 1\nR1 in out 1e4\nD1 out mid DA\nD2 mid 0 DB\nD3 0 out DA\n\
                .model DA D(IS=2.5n N=1.75)\n.model DB D(IS=200n N=1.3 RS=7)\n";
    let model = compile(&deck(text, &[]), &wanted(vec![])).unwrap();
    assert_eq!((model.states, model.ports()), (0, 3));
    let mut runtime = Runtime::new(model);
    assert!(runtime.rested());
    let diode = |is: f64, n: f64, v: f64| is * ((v / (n * VT)).exp() - 1.0) + 1e-12 * v;
    // The voltage across each of the two at a current: DA's junction,
    // and DB's with its 7 ohms.
    let across_a = |amps: f64| root(|v| diode(2.5e-9, 1.75, v) - amps, -20.0, 2.0);
    let across_b = |amps: f64| root(|v| diode(200e-9, 1.3, v) - amps, -20.0, 2.0) + 7.0 * amps;
    for volts in [-5.0, -0.3, 0.0, 0.2, 0.9, 2.0, 9.0] {
        // At an output of `out` the two in series carry the one current
        // at which their voltages add up to it (backwards, no more than
        // DA lets through), and D3 has the whole of it the other way.
        let through = |out: f64| {
            let amps = root(
                |amps| across_a(amps) + across_b(amps) - out,
                -2.5e-9 - 1.9e-11,
                0.1,
            );
            amps - diode(2.5e-9, 1.75, -out)
        };
        let expected = root(|out| out + 1e4 * through(out) - volts, -1.0, 1.8);
        let got = held(&mut runtime, volts);
        assert!(
            (got - expected).abs() < 5e-6,
            "{volts} V in: {got} and not {expected}"
        );
    }
    let solved = runtime.solved();
    assert_eq!(solved.held, 0);
    assert!(solved.worst < CAP, "{solved:?}");
}

/// A transistor with another stacked on it, a cascode: the lower one's
/// collector is the upper one's emitter, and that node is held by
/// their junctions only. The engine holds it by splitting each
/// junction as it does a diode's (`device::HELD`), and the circuit is
/// the same: the lower one's base current is what its resistor lets
/// through, its collector's BF times that, all of it goes up through
/// the upper one, whose base takes its share, and the node between
/// them sits a junction under the upper one's base:
/// IB = (VIN - VBE2) / RB, IC2 = BF IB, IC1 = IC2 BF / (BF + 1).
#[test]
fn a_transistor_stacked_on_another_carries_its_current() {
    let (is, bf) = (1e-14, 200.0);
    let text = "V_in in 0 DC 0 AC 1\nV_9V vcc 0 DC 9\nV_K k 0 DC 3\nRB in b 1e5\nRC vcc out 1e3\n\
                Q1 out k mid QA\nQ2 mid b 0 QA\n.model QA NPN(IS=1e-14 BF=200 BR=2)\n";
    let model = compile(&deck(text, &[]), &wanted(vec![])).unwrap();
    assert_eq!((model.states, model.ports()), (0, 4));
    let mut runtime = Runtime::new(model);
    assert!(runtime.rested());
    // Nothing in: nothing through either, and the output at the supply.
    let got = held(&mut runtime, 0.0);
    assert!((got - 9.0).abs() < 1e-6, "{got}");
    let lower = |volts: f64| {
        root(
            |vbe| (volts - vbe) / 1e5 - is / bf * ((vbe / VT).exp() - 1.0),
            0.3,
            0.9,
        )
    };
    for volts in [1.0, 2.0, 3.0] {
        let vbe2 = lower(volts);
        let through = bf * (volts - vbe2) / 1e5;
        let collector = through * bf / (bf + 1.0);
        let expected = 9.0 - 1e3 * collector;
        let got = held(&mut runtime, volts);
        // The reverse currents of the junctions that are off and
        // SPICE's picosiemens are in the model and not in the sum.
        assert!(
            (got - expected).abs() < 1e-5,
            "{volts} V in: {got} and not {expected}"
        );
        // The junctions' own voltages: the upper one's forward current
        // is the collector's, and the node between is that far under
        // its base.
        let vbe1 = VT * (collector / is + 1.0).ln();
        let voltages = runtime.voltages();
        assert!(
            (voltages[0] - vbe1).abs() < 1e-5,
            "{volts} V in: {voltages:?}"
        );
        assert!(
            (voltages[2] - vbe2).abs() < 1e-5,
            "{volts} V in: {voltages:?}"
        );
        // The lower one's collector, the node between, from its base.
        assert!(
            (voltages[2] - voltages[3] - (3.0 - vbe1)).abs() < 1e-5,
            "{volts} V in: {voltages:?}"
        );
    }
    assert_eq!(runtime.solved().held, 0);

    // A jump from rest is answered in the sample it comes in: nothing
    // here keeps a charge. From both off the solver has no answer for
    // it within its cap, and the step is taken in parts
    // (`runtime::PARTS`). It kept the last answer, and the model stood
    // there for as long as the input stayed.
    let mut runtime = Runtime::new(compile(&deck(text, &[]), &wanted(vec![])).unwrap());
    let mut output = [0.0; 2];
    runtime.process(&[1.0, 1.0], &mut output);
    let expected = 9.0 - 1e3 * bf * (1.0 - lower(1.0)) / 1e5 * bf / (bf + 1.0);
    for got in output {
        assert!((got - expected).abs() < 1e-5, "{got} and not {expected}");
    }
    let solved = runtime.solved();
    assert!(solved.held == 0 && solved.worst > CAP, "{solved:?}");
    // And what moves as a sound does is found as any other circuit's
    // is.
    let mut runtime = Runtime::new(compile(&deck(text, &[]), &wanted(vec![])).unwrap());
    let input: Vec<f64> = (0..4800)
        .map(|n| 1.0 + (TAU * 1000.0 * f64::from(n) / RATE).sin())
        .collect();
    let mut output = vec![0.0; 4800];
    runtime.process(&input[..1], &mut output[..1]);
    runtime.solved();
    runtime.process(&input[1..], &mut output[1..]);
    let solved = runtime.solved();
    assert!(solved.held == 0 && solved.worst < CAP, "{solved:?}");
    for (volts, got) in input.iter().zip(&output).skip(1) {
        let expected = if *volts > 0.3 {
            9.0 - 1e3 * bf * (volts - lower(*volts)) / 1e5 * bf / (bf + 1.0)
        } else {
            continue;
        };
        assert!(
            (got - expected).abs() < 1e-5,
            "{volts} V in: {got} and not {expected}"
        );
    }

    // Two PNPs the other way up are the same picture upside down.
    let text = "V_in in 0 DC 0 AC 1\nV_9V vcc 0 DC 9\nV_K k 0 DC 6\nRB in b 1e5\nRC 0 out 1e3\n\
                Q1 out k mid QA\nQ2 mid b vcc QA\n.model QA PNP(IS=1e-14 BF=200 BR=2)\n";
    let mut runtime = Runtime::new(compile(&deck(text, &[]), &wanted(vec![])).unwrap());
    for volts in [1.0, 2.0, 3.0] {
        let vbe2 = lower(volts);
        let expected = 1e3 * bf * (volts - vbe2) / 1e5 * bf / (bf + 1.0);
        let got = held(&mut runtime, 9.0 - volts);
        assert!(
            (got - expected).abs() < 1e-5,
            "{volts} V under the supply in: {got} and not {expected}"
        );
    }
    assert_eq!(runtime.solved().held, 0);
}

/// Two JFETs as a cascode, the upper one's gate at ground: the node
/// between them is held by gate junctions only. The lower one sets the
/// current by its gate, ID = BETA (VGS - VTO)^2, and the upper one
/// lets it through with its source as far over its gate as that
/// current needs: VMID = -VTO - sqrt(ID / BETA). With VTO = -2 V and
/// BETA = 1 mA/V^2, a gate at -1.2 V is 0.64 mA, the node between at
/// 1.2 V and the drain at 9 - 3.3k x 0.64 mA.
#[test]
fn a_jfet_stacked_on_another_carries_its_current() {
    let text = "V_in in 0 DC 0 AC 1\nV_9V vdd 0 DC 9\nRG in g 1e3\nRD vdd out 3.3e3\n\
                J1 out 0 mid JA\nJ2 mid g 0 JA\n.model JA NJF(VTO=-2 BETA=1m)\n";
    let model = compile(&deck(text, &[]), &wanted(vec![])).unwrap();
    assert_eq!(model.ports(), 4);
    let mut runtime = Runtime::new(model);
    assert!(runtime.rested());
    for (volts, milliamps) in [(-1.2, 0.64), (-1.5, 0.25), (-1.0, 1.0)] {
        let got = held(&mut runtime, volts);
        let expected = 9.0 - 3.3 * milliamps;
        assert!(
            (got - expected).abs() < 1e-5,
            "{volts} V at the gate: {got} and not {expected}"
        );
        // The upper one's gate to its source: the node between, the
        // other way.
        let between = 2.0 - milliamps.sqrt();
        let voltages = runtime.voltages();
        assert!(
            (voltages[0] + between).abs() < 1e-5,
            "{volts} V at the gate: {voltages:?}"
        );
    }
    assert_eq!(runtime.solved().held, 0);
}

/// The same diode with its series resistance and its capacitance: at
/// rest the resistance is one more in series, and a fast edge is held
/// back by the capacitance, as a resistor and a capacitor hold one.
/// Two diodes back to back are at one voltage, one of them the other
/// way up, but for what each loses in its own resistance: the solver
/// works one of them out and has the other from it, and what comes out
/// is what comes out when it works out both.
#[test]
fn diodes_back_to_back_are_solved_for_once_and_come_to_the_same() {
    // Two clippers, the second after a capacitor and with a different
    // pair, each diode with its own resistance and capacitance; a
    // diode from the one to the other, which follows nothing; and one
    // at the end of a resistor from the second, whose voltage is a
    // share of the second's but for what its own current does.
    let text = "V_in in 0 DC 0 AC 1\nR1 in a 2.2e3\nD1 a 0 DA\nD2 0 a DB\nC1 a b 100n\nR2 b 0 1e5\n\
                R3 b c 4.7e3\nD3 c 0 DB\nD4 0 c DB\nD5 0 c DA\nC2 c 0 1n\nR4 c out 1e4\nD6 a c DC\nD7 out 0 DC\n\
                R5 out 0 1e5\n\
                .model DA D(IS=2.5n N=1.75 RS=0.6 CJO=4p)\n.model DB D(IS=200n N=1.3 RS=7 CJO=20p)\n\
                .model DC D(IS=10f N=1 RS=2)\n";
    let model = compile(&deck(text, &[]), &stepping(4)).unwrap();
    assert_eq!(model.ports(), 7);
    let sine: Vec<f64> = (0..9600)
        .map(|n| {
            let t = f64::from(n) / RATE;
            // From nothing to four volts and back, so that every diode
            // is asleep, wakes and conducts hard.
            4.0 * (TAU * 5.0 * t).sin().abs() * (TAU * 440.0 * t).sin()
        })
        .collect();
    let mut fewer = Runtime::new(model.clone());
    let mut each = Runtime::new(model);
    each.solve_each();
    // D2 follows D1; D4, D5 and D7 follow D3; D6 follows none.
    assert_eq!((fewer.following(), each.following()), (4, 0));
    let (mut out_fewer, mut out_each) = (vec![0.0; sine.len()], vec![0.0; sine.len()]);
    fewer.process(&sine, &mut out_fewer);
    each.process(&sine, &mut out_each);
    let largest = out_each.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
    assert!(largest > 0.1, "{largest}");
    let apart = out_fewer
        .iter()
        .zip(&out_each)
        .fold(0.0_f64, |most, (a, b)| most.max((a - b).abs()));
    // Both are solved to a microvolt; they are the same far within it.
    assert!(apart < 1e-9, "{apart} V apart, of {largest} V");
    let (fewer, each) = (fewer.solved(), each.solved());
    assert_eq!((fewer.held, each.held), (0, 0));
    assert_eq!(fewer.iterations, each.iterations);
}

/// What the solver's equations are made of (which voltages are in
/// them, which are solved for, which follow another) is kept from one
/// step to the next, and made again only when a device wakes or goes to
/// sleep or a control has moved. Kept, it is what it would be made
/// again at every step: the samples are the same to the last bit, with
/// diodes that sleep, wake and conduct hard, some following others,
/// and a knob turned on the way.
#[test]
fn the_solvers_lists_kept_are_what_they_are_made_again_at_every_step() {
    // The two clippers of the test above, with a potentiometer between
    // them.
    let text = "V_in in 0 DC 0 AC 1\nR1 in a 2.2e3\nD1 a 0 DA\nD2 0 a DB\nC1 a b 100n\n\
                RV1_lo 0 w 5e4\nRV1_hi w b 5e4\n\
                R3 w c 4.7e3\nD3 c 0 DB\nD4 0 c DB\nD5 0 c DA\nC2 c 0 1n\nR4 c out 1e4\nD6 a c DC\nD7 out 0 DC\n\
                R5 out 0 1e5\n\
                .model DA D(IS=2.5n N=1.75 RS=0.6 CJO=4p)\n.model DB D(IS=200n N=1.3 RS=7 CJO=20p)\n\
                .model DC D(IS=10f N=1 RS=2)\n";
    let model = compile(
        &deck(text, &[]),
        &Wanted {
            over: 4,
            ..wanted(vec![pot("RV1", 1e5, Taper::Linear, 0.5)])
        },
    )
    .unwrap();
    assert_eq!(model.ports(), 7);
    let sine: Vec<f64> = (0..19_200)
        .map(|n| {
            let t = f64::from(n) / RATE;
            4.0 * (TAU * 5.0 * t).sin().abs() * (TAU * 440.0 * t).sin()
        })
        .collect();
    let mut kept = Runtime::new(model.clone());
    let mut again = Runtime::new(model);
    again.list_each();
    assert!(kept.following() > 0);
    let (mut out_kept, mut out_again) = (vec![0.0; sine.len()], vec![0.0; sine.len()]);
    let parts = sine
        .chunks(4800)
        .zip(out_kept.chunks_mut(4800))
        .zip(out_again.chunks_mut(4800));
    for (((from, out_kept), out_again), position) in parts.zip([0.5, 1.0, 0.05, 0.7]) {
        kept.set(0, position);
        again.set(0, position);
        kept.process(from, out_kept);
        again.process(from, out_again);
    }
    let largest = out_again.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
    assert!(largest > 0.1, "{largest}");
    let differ = out_kept
        .iter()
        .zip(&out_again)
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    assert_eq!(differ, 0, "of {}", sine.len());
    let (kept, again) = (kept.solved(), again.solved());
    assert_eq!(kept, again);
    // The solver was asked: there were steps its first guess did not
    // answer, which is where the lists are used.
    assert!(
        kept.iterations > kept.steps / 2 && kept.held == 0,
        "{kept:?}"
    );
}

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
                .subckt TUBE p g k\nB1 p k I=V(g,k)>0?1m:0\n.ends\n";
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

/// A triode as Koren's equations have it, written as the library
/// writes one: a source works a voltage out of the plate's and the
/// grid's, another makes the plate's current of it, and a diode behind
/// a resistor is the grid drawing current.
const TRIODE: &str = ".subckt TRIODE p g k\n.param mu=100 ex=1.4 kg1=1060 kp=600 kvb=300\n\
    Be1 e1 0 V=V(p,k)/kp*ln(1+exp(kp*(1/mu+V(g,k)/sqrt(kvb+V(p,k)*V(p,k)))))\nRe1 e1 0 1G\n\
    Bg1 p k I=2*uramp(V(e1))**ex/kg1\nRpk p k 1G\nRgi g gi 2k\nDgi gi k DG\n.ends TRIODE\n\
    .model DG D(IS=1n)\n";

/// Koren's plate current, written here from his equations and not from
/// the engine's reading of them.
fn koren(vpk: f64, vgk: f64) -> f64 {
    let (mu, ex, kg1, kp, kvb) = (100.0_f64, 1.4, 1060.0, 600.0, 300.0);
    let e1 = vpk / kp * (1.0 + (kp * (1.0 / mu + vgk / (kvb + vpk * vpk).sqrt())).exp()).ln();
    2.0 * e1.max(0.0).powf(ex) / kg1 + vpk / 1e9
}

/// A triode with a resistor to its plate and one under its cathode
/// comes to rest where Koren's equation and the two resistors agree,
/// and amplifies by the slope of that.
#[test]
fn a_triode_rests_and_amplifies_as_korens_equations_say() {
    let text = format!(
        "V_in in 0 DC 0 AC 1\nV_B b 0 DC 300\nRG in g 68e3\nRL g 0 1e6\nRP b out 100e3\n\
         RK k 0 1.5e3\nX_V1 out g k TRIODE\n{TRIODE}"
    );
    let read = deck(&text, &[]);
    assert!(read.refused.is_empty(), "{:?}", read.refused);
    // The voltage one source sets is written out in the other, and the
    // resistor that only loaded it is gone.
    let names: Vec<&str> = read
        .elements
        .iter()
        .map(daudio_live::Element::name)
        .collect();
    assert!(
        !names.contains(&"x_v1.re1") && !names.contains(&"x_v1.be1"),
        "{names:?}"
    );
    let behaved = read
        .elements
        .iter()
        .find_map(|element| match element {
            daudio_live::Element::Behaved { reads, a, b, .. } => Some((reads.clone(), a, b)),
            _ => None,
        })
        .unwrap();
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(behaved.0, [pair("out", "k"), pair("g", "k")]);
    assert_eq!((behaved.1.as_str(), behaved.2.as_str()), ("out", "k"));

    let mut runtime = Runtime::new(compile(&read, &wanted(vec![])).unwrap());
    assert!(runtime.rested());
    // The plate for a grid held at some voltage: the cathode's current
    // is the plate's, the grid's being nothing while it is negative.
    let plate = |grid: f64| {
        let current = root(
            |i| koren(300.0 - i * 100e3 - i * 1.5e3, grid - i * 1.5e3) - i,
            0.0,
            3e-3,
        );
        300.0 - current * 100e3
    };
    let got = held(&mut runtime, 0.0);
    // The grid's diode leaks a nanoamp into a megohm, a millivolt at
    // the grid and some sixty at the plate; the sum above has none.
    assert!(
        (got - plate(0.0)).abs() < 0.1,
        "{got} and not {}",
        plate(0.0)
    );
    assert!((150.0..250.0).contains(&got), "{got}");
    // A small 1 kHz tone comes out larger by the slope of that, less
    // what the grid's divider takes: 1 Meg over 1.068 Meg.
    let slope = (plate(1e-3) - plate(-1e-3)) / 2e-3 * 1e6 / 1.068e6;
    assert!(slope < -20.0, "{slope}");
    let count = 9600;
    let input: Vec<f64> = (0..count)
        .map(|n| 1e-3 * (TAU * 1000.0 * n as f64 / RATE).sin())
        .collect();
    let mut output = vec![0.0; count];
    runtime.process(&input, &mut output);
    let got = part_at(&output[count / 2..], 1000.0) / 1e-3;
    assert!(
        (got - slope.abs()).abs() < 0.005 * slope.abs(),
        "{got} and the slope is {slope}"
    );
}

/// A grid driven positive draws current through the resistor in front
/// of it, and stays near the cathode: the grid's own equation, the
/// plate's and the three resistors, solved here one inside the other.
#[test]
fn a_grid_driven_positive_draws_current_and_is_held() {
    let text = format!(
        "V_in in 0 DC 0 AC 1\nV_B b 0 DC 300\nRG in g 68e3\nRP b out 100e3\n\
         RK k 0 1.5e3\nX_V1 out g k TRIODE\n{TRIODE}"
    );
    let mut runtime = Runtime::new(compile(&deck(&text, &[]), &wanted(vec![])).unwrap());
    let drive = 10.0;
    // For a grid voltage: the current into the grid is what the
    // resistor gives, the plate's is where Koren and the resistors
    // agree with that current added under the cathode, and the diode
    // must carry the grid's.
    let at = |grid: f64| -> (f64, f64, f64) {
        let into = (drive - grid) / 68e3;
        let plate = root(
            |i| {
                koren(
                    300.0 - i * 100e3 - (i + into) * 1.5e3,
                    grid - (i + into) * 1.5e3,
                ) - i
            },
            0.0,
            3e-3,
        );
        let cathode = (plate + into) * 1.5e3;
        // The diode behind its 2 k, with the nanoamp it carries
        // backwards and SPICE's picosiemens left out.
        let across = grid - cathode - into * 2e3;
        (
            into - 1e-9 * ((across / VT).exp() - 1.0),
            300.0 - plate * 100e3,
            cathode,
        )
    };
    let grid = root(|grid| at(grid).0, 0.0, 5.0);
    let got = held(&mut runtime, drive);
    assert!(
        (got - at(grid).1).abs() < 0.05,
        "{got} and not {}",
        at(grid).1
    );
    // Ten volts in, and the grid is within a volt of the cathode: the
    // rest is across the resistor in front of it.
    assert!(grid - at(grid).2 < 1.0, "{grid} and {}", at(grid).2);
}

/// A pentode's plate current depends on three voltages: the screen's,
/// the grid's and the plate's. With the screen and the grid held, the
/// plate comes to where Koren's equation and its resistor agree.
#[test]
fn a_pentode_reads_three_voltages() {
    let text = "V_in in 0 DC 0 AC 1\nV_B b 0 DC 400\nV_S s 0 DC 250\nV_G bias 0 DC -20\n\
                RG in g 1e5\nRB bias g 1e5\nRP b out 2e3\nX_V1 out s g 0 PENTODE\n\
                .subckt PENTODE p g2 g k\n.param mu=11 ex=1.35 kg1=650 kp=60 kvb=24 kg2=4200\n\
                Be1 e1 0 V=max(V(g2,k),1)/kp*ln(1+exp(kp*(1/mu+V(g,k)/max(V(g2,k),1))))\n\
                Re1 e1 0 1G\nBg1 p k I=2*uramp(V(e1))**ex/kg1*atan(V(p,k)/kvb)\n\
                Bg2 g2 k I=uramp(V(g2,k)/mu+V(g,k))**ex/kg2\nRpk p k 1G\n.ends PENTODE\n";
    let read = deck(text, &[]);
    assert!(read.refused.is_empty(), "{:?}", read.refused);
    let mut runtime = Runtime::new(compile(&read, &wanted(vec![])).unwrap());
    assert!(runtime.rested());
    let current = |plate: f64, grid: f64| {
        let (mu, ex, kg1, kp, kvb) = (11.0_f64, 1.35, 650.0, 60.0, 24.0);
        let e1 = 250.0 / kp * (1.0 + (kp * (1.0 / mu + grid / 250.0)).exp()).ln();
        2.0 * e1.powf(ex) / kg1 * (plate / kvb).atan() + plate / 1e9
    };
    for drive in [0.0, 8.0, -8.0] {
        // The grid is halfway between the bias and what goes in.
        let grid = (drive - 20.0) / 2.0;
        let plate = root(|v| (400.0 - v) / 2e3 - current(v, grid), 0.0, 400.0);
        let got = held(&mut runtime, drive);
        assert!((got - plate).abs() < 1e-3, "{drive}: {got} and not {plate}");
    }
}

/// An op-amp whose input stage runs out of current cannot move its
/// output faster than that current charges its capacitor: 10 uA into
/// 1 nF is 10 V a millisecond, whatever is asked of it.
#[test]
fn an_op_amp_slews_no_faster_than_its_input_stage_allows() {
    let text = "V_in in 0 DC 0 AC 1\nV_P vcc 0 DC 15\nV_N vee 0 DC -15\nRL out 0 1e4\n\
                X_U1 in out vcc vee out SLOW\n\
                .subckt SLOW inp inn vp vn out\nRid inp inn 1T\nBmid mid 0 V=(V(vp)+V(vn))/2\n\
                Bg1 mid x I=10u*tanh(100*V(inp,inn))\nRp x mid 1G\nCp x mid 1n\n\
                E1 xo 0 x 0 1\nRo xo out 60\n.ends SLOW\n";
    let read = deck(text, &["X_U1"]);
    assert!(read.refused.is_empty() && read.ideal.is_empty(), "{read:?}");
    let mut runtime = Runtime::new(compile(&read, &wanted(vec![])).unwrap());
    // A step of 4 V: at 10 V a millisecond it takes 0.4 ms, 19 samples.
    let mut input = vec![0.0; 480];
    input[100..].fill(4.0);
    let mut output = vec![0.0; 480];
    runtime.process(&input, &mut output);
    let rate = (output[112] - output[104]) / 8.0 * RATE;
    assert!((rate - 1e4).abs() < 100.0, "{rate} V/s");
    assert!(output[108] > 1.0 && output[108] < 3.0, "{}", output[108]);
    // And it arrives, and follows a small step with no such limit.
    assert!((output[479] - 4.0).abs() < 1e-3, "{}", output[479]);
    assert_eq!(runtime.solved().held, 0);
}

/// A fixed current through a resistor is their product across it, and
/// a current set by a sum of voltages is a conductance.
#[test]
fn a_fixed_current_and_one_a_voltage_sets() {
    let text = "V_in in 0 DC 0 AC 1\nI1 0 out DC 2m\nR1 out 0 1e3\nB1 0 out I=1m*V(in)\n";
    let read = deck(text, &[]);
    assert!(read.refused.is_empty(), "{:?}", read.refused);
    let mut runtime = Runtime::new(compile(&read, &wanted(vec![])).unwrap());
    assert!((held(&mut runtime, 0.0) - 2.0).abs() < 1e-9);
    assert!((held(&mut runtime, 0.5) - 2.5).abs() < 1e-9);
}

/// What of an expression the engine does not play is said with the
/// source it is of.
#[test]
fn a_source_the_engine_cannot_play_is_said() {
    for (lines, why) in [
        (
            "B1 a 0 V=tanh(V(in))\nR1 a out 1e3\n",
            "b1 is a voltage set by an expression with r1 on it",
        ),
        (
            "B1 a b V=tanh(V(in))\nR1 a 0 1e3\nR2 b 0 1e3\n",
            "b1 is a voltage set by an expression between two nodes neither of which is ground",
        ),
        (
            "B1 a 0 V=tanh(V(b))\nB2 b 0 V=tanh(V(a))\nB3 0 out I=V(a)*V(b)\n",
            "b3 is a source set by expressions that read one another in a ring",
        ),
        (
            "B1 0 out I=V(in)*I(V_in)\n",
            "b1 is a source set by an expression the live engine does not play: it reads a \
             current",
        ),
        (
            "B1 0 out R=1k\n",
            "b1 is a source that sets neither a voltage nor a current",
        ),
        (
            "I1 0 out SIN(0 1m 1k)\n",
            "i1 is it is not a source of a fixed current",
        ),
    ] {
        let text = format!("V_in in 0 DC 0 AC 1\nRO out 0 1e3\n{lines}");
        let said = compile(&deck(&text, &[]), &wanted(vec![])).unwrap_err();
        assert!(
            said.iter().any(|one| one.starts_with(why)),
            "{lines}: {said:?}"
        );
    }
}

/// A valve written with other equations than Koren's is played as it is
/// written: here the cathode's current is a power of the logarithm of
/// an exponential, and the grid's current is an expression of its own
/// and not a diode, the form Dempwolf and Zölzer give a triode. The
/// figures are ours and of no tube. At rest the plate stands where
/// those two equations and the circuit's resistors agree, worked out
/// here from the equations themselves; with the grid driven positive
/// the grid's own current holds it.
#[test]
fn a_valve_written_with_other_equations_is_played_as_they_are_written() {
    let text = "V_in in 0 DC 0 AC 1\nV_B b 0 DC 300\nRG in g 68e3\nRL g 0 1e6\nRP b out 100e3\n\
                RK k 0 1.5e3\nX_V1 out g k OTHER\n\
                .subckt OTHER p g k\n.param g=2m mu=100 c=3 gam=1.3 gg=600u cg=10 xi=1.3\n\
                Bk p k I=g*(ln(1+exp(c*(V(p,k)/mu+V(g,k))))/c)**gam-gg*(ln(1+exp(cg*V(g,k)))/cg)**xi\n\
                Bg g k I=gg*(ln(1+exp(cg*V(g,k)))/cg)**xi\n.ends OTHER\n";
    let read = deck(text, &[]);
    assert!(read.refused.is_empty(), "{:?}", read.refused);
    let mut runtime = Runtime::new(compile(&read, &wanted(vec![])).unwrap());
    assert!(runtime.rested());
    let cathode = |vpk: f64, vgk: f64| {
        2e-3 * ((1.0 + (3.0 * (vpk / 100.0 + vgk)).exp()).ln() / 3.0).powf(1.3)
    };
    let grid = |vgk: f64| 600e-6 * ((1.0 + (10.0 * vgk).exp()).ln() / 10.0).powf(1.3);
    // The grid is fed from the input through 68k with 1 Meg to ground:
    // the input times 1/1.068 behind 63.67k.
    let behind = 68e3 * 1e6 / 1.068e6;
    let plate = |input: f64| {
        let (mut into_grid, mut into_plate) = (0.0, 0.0);
        for _ in 0..200 {
            let at_cathode = |into_plate: f64| (into_plate + into_grid) * 1.5e3;
            into_plate = root(
                |i| {
                    let vgk = input / 1.068 - into_grid * behind - at_cathode(i);
                    cathode(300.0 - i * 100e3 - at_cathode(i), vgk) - grid(vgk) - i
                },
                0.0,
                3e-3,
            );
            into_grid = root(
                |i| grid(input / 1.068 - i * behind - (into_plate + i) * 1.5e3) - i,
                0.0,
                1e-3,
            );
        }
        300.0 - into_plate * 100e3
    };
    let got = held(&mut runtime, 0.0);
    assert!(
        (got - plate(0.0)).abs() < 1e-3,
        "{got} and not {}",
        plate(0.0)
    );
    assert!((150.0..250.0).contains(&got), "{got}");
    // Driven 10 V positive, the grid takes current through its 68k and
    // the plate comes down to where the equations say.
    let got = held(&mut runtime, 10.0);
    assert!(
        (got - plate(10.0)).abs() < 1e-3,
        "{got} and not {}",
        plate(10.0)
    );
    assert!(got < 100.0, "{got}");
    assert_eq!(runtime.solved().held, 0);
}

/// A transformer of two windings on one core, ten turns to one, with
/// what of the flux of one does not go through the other: a source
/// behind 1k into 10 H, and 0.1 H into 8 ohms. What comes out is the two
/// windings' equations solved here by hand, at the frequency the
/// trapezoidal rule takes 1 kHz for, and it is the other way up when
/// the secondary is.
#[test]
fn two_windings_on_a_core_are_a_transformer_with_its_leakage() {
    let text = "V_in in 0 DC 0 AC 1\nR1 in p 1e3\nL_p p 0 10\nL_s out 0 0.1\nR2 out 0 8\n\
                K1 L_p L_s 0.999\n";
    let read = deck(text, &[]);
    assert!(read.refused.is_empty(), "{:?}", read.refused);
    let runtime = Runtime::new(compile(&read, &wanted(vec![])).unwrap());
    // (R1 + sL1) i1 + sM i2 = 1 and sM i1 + (R2 + sL2) i2 = 0, with s
    // the rule's: out = -R2 i2 = R2 sM / ((R1 + sL1)(R2 + sL2) - s²M²).
    let exact = |hertz: f64| {
        let w = 2.0 * RATE * (std::f64::consts::PI * hertz / RATE).tan();
        let (l1, l2, r1, r2) = (10.0_f64, 0.1, 1e3, 8.0);
        let m = 0.999 * (l1 * l2).sqrt();
        // The bottom: its real and its imaginary part.
        let real = r1 * r2 - w * w * (l1 * l2 - m * m);
        let imaginary = w * (r1 * l2 + r2 * l1);
        r2 * w * m / real.hypot(imaginary)
    };
    for hertz in [50.0, 1000.0, 10_000.0] {
        let (gain, _) = runtime.response(hertz);
        assert!(
            (gain - exact(hertz)).abs() < 1e-9,
            "{hertz}: {gain} and {}",
            exact(hertz)
        );
    }
    // Near enough a tenth less what the 1k and the 8 ohms seen through
    // it (800) take, in the middle; less at the bottom, where 10 H is
    // not much against the two side by side (7 Hz), and at the top,
    // where the leakage is.
    let middle = runtime.response(1000.0).0;
    assert!((middle - 0.1 * 800.0 / 1800.0).abs() < 1e-3, "{middle}");
    assert!(runtime.response(3.0).0 < 0.9 * middle);
    assert!(runtime.response(20_000.0).0 < 0.9 * middle);
    // Wound the other way, it comes out the other way up.
    let other = deck(&text.replace("L_s out 0", "L_s 0 out"), &[]);
    let other = Runtime::new(compile(&other, &wanted(vec![])).unwrap());
    let (a, b) = (runtime.response(1000.0), other.response(1000.0));
    assert!((a.0 - b.0).abs() < 1e-12);
    assert!(
        ((a.1 - b.1).abs() - std::f64::consts::PI).abs() < 1e-9,
        "{a:?} {b:?}"
    );
}

/// Couplings that cannot be are said: an inductor that is not there,
/// and three windings of which two are each wholly coupled to the
/// third and hardly to each other.
#[test]
fn couplings_no_core_could_have_are_refused() {
    let text = "V_in in 0 DC 0 AC 1\nR1 in p 1e3\nL_p p 0 10\nL_s out 0 0.1\nR2 out 0 8\n";
    let missing = deck(&format!("{text}K1 L_p L_x 0.9\n"), &[]);
    assert_eq!(
        compile(&missing, &wanted(vec![])).unwrap_err(),
        ["k1 couples l_x, and there is no such inductor"]
    );
    let much = deck(
        &format!("{text}L_t t 0 1\nR3 t 0 8\nK1 L_p L_s 1\nK2 L_p L_t 1\nK3 L_s L_t 0.1\n"),
        &[],
    );
    assert_eq!(
        compile(&much, &wanted(vec![])).unwrap_err(),
        [
            "the windings l_p, l_s, l_t share more flux than a core can give them: their couplings \
          cannot all be so"
        ]
    );
    let unread = deck(&format!("{text}K1 L_p L_s 1.5\n"), &[]);
    assert_eq!(unread.refused.len(), 1, "{:?}", unread.refused);
}

/// A cut lets one side of a node see the other a step late. A source
/// behind 1k, and 9k to ground that is moved to the far side of the
/// node between them: what comes out is the input less a ninth of what
/// came out two steps before, which a step of one volt shows; at rest
/// it is the divider's nine tenths, for nothing is lost; and it
/// settles. With 500 ohms moved, which take more than the 1k gives way
/// to, it does not, and that is found without playing it.
#[test]
fn a_cut_lets_one_side_of_a_node_see_the_other_a_step_late() {
    let text = "V_in in 0 DC 0 AC 1\nR1 in out 1e3\nR2 out 0 9e3\n";
    let mut cut = deck(text, &[]);
    cut.cut(
        &Cut {
            node: "out".to_owned(),
            moved: vec!["R2".to_owned()],
        },
        0,
    )
    .unwrap();
    let model = compile(&cut, &wanted(vec![])).unwrap();
    assert_eq!(model.states, 2);
    let mut runtime = Runtime::new(model);
    assert!(runtime.rested());
    let mut out = vec![0.0; 40];
    runtime.process(&[1.0; 40], &mut out);
    let mut exact = vec![0.0_f64; 40];
    for n in 0..40 {
        exact[n] = 1.0 - if n >= 2 { exact[n - 2] / 9.0 } else { 0.0 };
    }
    for (n, (out, exact)) in out.iter().zip(&exact).enumerate() {
        assert!((out - exact).abs() < 1e-12, "{n}: {out} and {exact}");
    }
    assert!((out[39] - 0.9).abs() < 1e-9, "{}", out[39]);
    // What is left of a disturbance after a step: the root of a ninth,
    // for it comes round every two.
    assert!(
        (runtime.grows() - 1.0 / 3.0).abs() < 1e-6,
        "{}",
        runtime.grows()
    );
    let mut heavy = deck(&text.replace("9e3", "5e2"), &[]);
    heavy
        .cut(
            &Cut {
                node: "out".to_owned(),
                moved: vec!["r2".to_owned()],
            },
            0,
        )
        .unwrap();
    let heavy = Runtime::new(compile(&heavy, &wanted(vec![])).unwrap());
    assert!(
        (heavy.grows() - 2.0_f64.sqrt()).abs() < 1e-6,
        "{}",
        heavy.grows()
    );
    // What cannot be cut is said.
    let mut whole = deck(text, &[]);
    let at = |node: &str, moved: &str| Cut {
        node: node.to_owned(),
        moved: vec![moved.to_owned()],
    };
    assert_eq!(
        whole.cut(&at("0", "R2"), 0).unwrap_err(),
        "ground is not cut"
    );
    assert_eq!(
        whole.cut(&at("in", "R2"), 0).unwrap_err(),
        "nothing of R2 is joined to in"
    );
}

/// Two pairs of diodes with a megohm between them are one group of
/// devices, for each moves the other a little within a step. Cuts are
/// looked for and found at the far pair, each diode of which sees its
/// node a step late: the capacitor there holds the node against what a
/// diode takes. After them the far diodes are solved one at a time,
/// and what the cut model does to a small signal and to a loud sine is
/// the uncut model's nearly. A circuit with one device has nothing to
/// part.
#[test]
fn a_cut_is_proposed_where_it_parts_the_devices_and_changes_little() {
    let text = "V_in in 0 DC 0 AC 1\nR1 in a 4.7e3\nD1 a 0 D_X\nD2 0 a D_X\nR2 a out 1e6\n\
                C1 out 0 1e-9\nD3 out 0 D_X\nD4 0 out D_X\n.model D_X D(IS=2.5n N=1.75)\n";
    let read = deck(text, &[]);
    let asked = stepping(2);
    assert_eq!(compile(&read, &asked).unwrap().blocks.len(), 1);
    let found = propose(&read, &asked, 0.1, &[0.1, 1.0]).unwrap();
    assert_eq!(found.before, [4]);
    assert_eq!(found.after, [2, 1, 1], "{found:?}");
    let cut = |moved: &str| Cut {
        node: "out".to_owned(),
        moved: vec![moved.to_owned()],
    };
    assert_eq!(found.cuts, [cut("d3"), cut("d4")], "{found:?}");
    assert!(found.differs < 0.05 && found.off < 0.01, "{found:?}");
    assert!((found.share() - 10.0 / 64.0).abs() < 1e-12);
    assert!(found.tried == 20 && found.kept < found.tried, "{found:?}");
    // The proposal is a model that compiles, with two states a cut.
    let mut split = read.clone();
    for (number, cut) in found.cuts.iter().enumerate() {
        split.cut(cut, number).unwrap();
    }
    let (whole, split) = (
        compile(&read, &asked).unwrap(),
        compile(&split, &asked).unwrap(),
    );
    assert_eq!(split.states, whole.states + 4);
    assert_eq!(split.blocks.len(), 3);
    let one = deck(
        "V_in in 0 DC 0 AC 1\nR1 in out 4.7e3\nD1 out 0 D_X\n.model D_X D(IS=2.5n N=1.75)\n",
        &[],
    );
    let found = propose(&one, &asked, 0.1, &[0.1]).unwrap();
    assert!(
        found.cuts.is_empty() && found.after == found.before,
        "{found:?}"
    );
}

/// A transformer whose core saturates, written with what the engine
/// plays already: the flux is what a capacitor makes of the primary's
/// volts, and the current that magnetizes the core a source set by an
/// expression of the flux, a tenth of an ampere a volt-second and
/// 4 kA for its cube, beside windings that are coupled. No circuit
/// file writes a core so yet. ngspice 47 was asked for what comes out
/// of 50 Hz behind 10 ohms into 8 ohms on a tenth of the turns, every
/// 240 samples from the 2400th: at 10 V, where the core is hardly
/// bent, and at 40 V, where the output's crest is 3.16 V and not the
/// 3.9 V of the ratio. The engine stepping once a sample is within a
/// hundredth of the crest of each.
#[test]
fn a_core_that_saturates_is_played_as_it_is_written() {
    let text = "V_in in 0 DC 0 AC 1\nR1 in p 10\nG1 0 lam p 0 1\nC1 lam 0 1\nR2 lam 0 1e6\n\
                Bm p 0 I=V(lam)/10+4e3*V(lam)*V(lam)*V(lam)\nL_p p 0 100\nL_s out 0 1\n\
                K1 L_p L_s 0.999\nR3 out 0 8\n";
    let read = deck(text, &[]);
    assert!(read.refused.is_empty(), "{:?}", read.refused);
    let asked: [(f64, [f64; 10]); 2] = [
        (
            10.0,
            [
                -0.061_740_931_6,
                -0.981_018_722,
                0.038_335_380_9,
                0.980_752_95,
                -0.050_928_278_9,
                -0.980_901_583,
                0.043_835_443,
                0.980_820_371,
                -0.047_731_522_4,
                -0.980_865_611,
            ],
        ),
        (
            40.0,
            [
                -1.273_725_15,
                -3.164_648_07,
                1.273_725_15,
                3.164_648_07,
                -1.273_725_15,
                -3.164_648_07,
                1.273_725_15,
                3.164_648_07,
                -1.273_725_15,
                -3.164_648_07,
            ],
        ),
    ];
    for (volts, theirs) in asked {
        let mut runtime = Runtime::new(compile(&read, &wanted(vec![])).unwrap());
        let input: Vec<f64> = (0..4800)
            .map(|n| volts * (TAU * 50.0 * f64::from(n) / RATE).sin())
            .collect();
        let mut out = vec![0.0; 4800];
        runtime.process(&input, &mut out);
        assert_eq!(runtime.solved().held, 0);
        let crest = theirs.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
        for (at, theirs) in theirs.iter().enumerate() {
            let ours = out[2400 + 240 * at];
            assert!(
                (ours - theirs).abs() < 0.01 * crest,
                "{volts} V, sample {}: {ours} and ngspice's {theirs}",
                2400 + 240 * at
            );
        }
    }
}
