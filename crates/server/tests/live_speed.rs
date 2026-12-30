//! What a block costs the live engine, on circuits made for it
//! (`common::made`): a pedal of some fifty parts, half of it, and two of
//! it in a row. None is a reference circuit, and nothing here knows one.
//!
//! The figures are written out, with the model's size and what the
//! solver took. What is held is what does not depend on the computer:
//! that the solver has an answer for every step of each, whether the
//! model steps eight times a sample, four times or twice; and that
//! solving for fewer voltages, where some follow others, gives the
//! sound that solving for each of them does.

mod common;

use std::time::Instant;

use common::made::{pedal, small};
use daudio_core::models::Library;
use daudio_server::live;

/// What goes in: a chord as a guitar gives it, three notes that are no
/// multiples of each other, swelling and dying away, a quarter of a volt
/// at the most.
fn chord(rate: f64, seconds: f64) -> Vec<f64> {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    (0..(rate * seconds) as usize)
        .map(|n| {
            let t = n as f64 / rate;
            let swell = (std::f64::consts::TAU * 1.5 * t).sin().abs();
            0.25 * swell
                * [110.0, 164.81, 277.18]
                    .iter()
                    .map(|hertz| (std::f64::consts::TAU * hertz * t).sin() / 3.0)
                    .sum::<f64>()
        })
        .collect()
}

/// What blocks of 128 samples cost: the mean and the longest, in
/// microseconds, the best of `rounds` runs of the whole sound for the
/// mean (other work on the computer only ever adds), with what the
/// solver took.
struct Cost {
    mean: f64,
    longest: f64,
    solved: daudio_live::Solved,
    out: Vec<f64>,
    /// How many of the devices' voltages follow another's.
    following: usize,
}

/// `each`: every voltage solved for itself, those that follow another's
/// too.
fn cost(model: &daudio_live::Compiled, input: &[f64], rounds: usize, each: bool) -> Cost {
    let mut best: Option<Cost> = None;
    for _ in 0..rounds {
        let mut runtime = daudio_live::Runtime::new(model.clone());
        if each {
            runtime.solve_each();
        }
        let following = runtime.following();
        let mut out = vec![0.0; input.len()];
        let (mut total, mut longest, mut blocks) = (0.0_f64, 0.0_f64, 0_u32);
        for (from, to) in input.chunks(128).zip(out.chunks_mut(128)) {
            let started = Instant::now();
            runtime.process(from, to);
            let took = started.elapsed().as_secs_f64() * 1e6;
            total += took;
            longest = longest.max(took);
            blocks += 1;
        }
        let one = Cost {
            mean: total / f64::from(blocks),
            longest,
            solved: runtime.solved(),
            out,
            following,
        };
        if best.as_ref().is_none_or(|best| one.mean < best.mean) {
            best = Some(one);
        }
    }
    best.unwrap()
}

/// What a block costs for each made circuit at each stepping, written
/// out; and the solver has an answer for every step of each.
#[test]
fn what_a_block_costs_for_circuits_of_several_sizes() {
    let rates: &[f64] = if std::env::var("DAUDIO_SPEED_RATES").is_ok() {
        &[44_100.0, 48_000.0]
    } else {
        &[48_000.0]
    };
    // Once through, for what is held; `DAUDIO_SPEED_ROUNDS=3` for
    // figures to write down, the best of so many.
    let rounds = std::env::var("DAUDIO_SPEED_ROUNDS")
        .ok()
        .and_then(|rounds| rounds.parse().ok())
        .unwrap_or(1);
    for &rate in rates {
        let input = chord(rate, 2.0);
        let lasts = 128.0 / rate * 1e6;
        for (name, circuit) in [
            ("small", small()),
            ("pedal", pedal(1)),
            ("two pedals", pedal(2)),
        ] {
            for over in [8, 4, 2] {
                let made = live::compile_stepping(&circuit, Library::generic(), rate, Some(over))
                    .unwrap_or_else(|said| panic!("{name}: {said:?}"));
                let model = &made.model;
                let cost = cost(model, &input, rounds, false);
                let each_one = self::cost(model, &input, rounds, true);
                #[allow(clippy::cast_precision_loss)]
                let each = cost.solved.iterations as f64 / cost.solved.steps.max(1) as f64;
                let largest = cost.out.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
                let apart = cost
                    .out
                    .iter()
                    .zip(&each_one.out)
                    .fold(0.0_f64, |most, (a, b)| most.max((a - b).abs()));
                eprintln!(
                    "{name} ({} parts, {} states, {} device voltages in {} groups of at most {}, \
                     {} variable resistances; advised {}) at {rate} Hz stepping {over}: a block \
                     takes {:.0} us of {lasts:.0} ({:.0} %), the longest {:.0} us; the solver \
                     {each:.2} steps a step, {} at most, {} without an answer of {}; {} of the \
                     voltages follow another, and with each solved for itself a block takes \
                     {:.0} us and what comes out is {apart:.1e} V from this at the most, of \
                     {largest:.2} V",
                    circuit.components.len(),
                    model.states,
                    model.ports(),
                    model.blocks.len(),
                    model
                        .blocks
                        .iter()
                        .map(|block| block
                            .iter()
                            .map(|device| model.devices[*device].size())
                            .sum::<usize>())
                        .max()
                        .unwrap_or(0),
                    model.variables,
                    made.advised,
                    cost.mean,
                    100.0 * cost.mean / lasts,
                    cost.longest,
                    cost.solved.worst,
                    cost.solved.held,
                    cost.solved.steps,
                    cost.following,
                    each_one.mean,
                );
                assert!(cost.out.iter().all(|sample| sample.is_finite()), "{name}");
                // An answer for every step, however seldom it steps:
                // a step without one keeps the devices where they were,
                // which is not the circuit.
                assert_eq!(cost.solved.held, 0, "{name} stepping {over}");
                // Fewer unknowns are the same equations, and each way
                // every device's voltage is solved to a microvolt
                // (`WITHIN`): where one way takes a step of the solver
                // more than the other, the two are that far apart at a
                // device, and at the output what the circuit makes of
                // it. A hundred times it is ours, for what a circuit
                // makes of it; where both take the same steps they are
                // some 1e-11 V apart.
                assert!(
                    apart <= 100.0 * daudio_live::runtime::WITHIN * largest.max(1.0),
                    "{name} stepping {over}: {apart} V apart"
                );
                assert_eq!(each_one.solved.held, 0, "{name} stepping {over}");
            }
        }
    }
}
