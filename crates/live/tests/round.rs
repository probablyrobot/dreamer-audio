//! A round worked out ahead by a model slower than the sound, and a
//! knob turned on it: what is heard from where the knob is turned is,
//! sample for sample, what the model gives when it runs on without a
//! break and the knob is turned at that place.
//!
//! Nothing here keeps time. One who makes and an output are stepped by
//! a clock of samples: a block of the model takes `share` of what it
//! lasts, and what either tells the other arrives a little later, as it
//! does between two threads.

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use daudio_live::round::{Ask, FADE, Heard, NONE, Plan, Step};
use daudio_live::{Deck, Hints, Knob, Runtime, Taper, Wanted, compile};

const RATE: f64 = 48_000.0;
const BLOCK: usize = 128;
/// How long what one tells the other is on its way, in samples.
const WAY: f64 = 64.0;

/// A clipper behind a potentiometer and a capacitor: it remembers, it
/// bends, and its knob changes how much.
fn clipper() -> Runtime {
    let text = "V_in in 0 DC 0 AC 1\nR1 in a 2.2e3\nC1 a b 100n\nRV1_hi b w 5e4\nRV1_lo w 0 5e4\n\
                R2 w c 4.7e3\nD1 c 0 DA\nD2 0 c DA\nC2 c 0 10n\nR3 c out 1e4\nR4 out 0 1e5\n\
                .model DA D(IS=2.5n N=1.75 RS=0.6 CJO=4p)\n";
    let deck = Deck::read(
        text,
        &Hints {
            input: "V_in",
            opamps: BTreeSet::new(),
        },
    );
    let model = compile(
        &deck,
        &Wanted {
            rate: RATE,
            over: 2,
            output: "out".to_owned(),
            knobs: vec![Knob::Pot {
                name: "RV1".to_owned(),
                lo: "RV1_lo".to_owned(),
                hi: "RV1_hi".to_owned(),
                ohms: 1e5,
                taper: Taper::Linear,
                end: 1.0,
                base: 81.0,
                at: 0.5,
            }],
        },
    )
    .unwrap();
    let mut runtime = Runtime::new(model);
    runtime.set(0, 0.3);
    runtime.settle();
    runtime
}

/// A signal that is not the same anywhere in its round.
fn signal(length: usize) -> Vec<f64> {
    (0..length)
        .map(|n| {
            #[allow(clippy::cast_precision_loss)]
            let along = n as f64 / length as f64;
            3.0 * (TAU * 3.0 * along).sin() * (TAU * 41.0 * along).sin()
                + 0.5 * (TAU * 173.0 * along).sin()
        })
        .collect()
}

/// A number from a seed: the same every time.
fn random(seed: &mut u64) -> f64 {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    #[allow(clippy::cast_precision_loss)]
    let unit = (*seed >> 11) as f64 / (1_u64 << 53) as f64;
    unit
}

/// A block that was made: where in the round, with the knob where, and
/// the model as it left it.
struct Made {
    at: usize,
    knob: f64,
    /// Whether the model was put back before it, or is another.
    moved: bool,
    end: Runtime,
}

/// What the one who makes tells the output.
enum Told {
    Copy(usize, usize),
    Wrote {
        side: usize,
        at: usize,
        samples: Vec<f32>,
        block: usize,
        end: usize,
    },
    Ask(Ask),
}

/// One sample that was heard: the side and the place it was read from,
/// the block that had made what was there, and what was given.
#[derive(Clone, Copy)]
struct Sample {
    side: usize,
    at: usize,
    block: usize,
    /// What was there, and what was given: the same but where a step
    /// is being taken out.
    there: f32,
    value: f32,
    /// Whether a step was taken out from this sample on.
    step: bool,
}

struct Bench {
    length: usize,
    input: Vec<f64>,
    /// What a block takes of what it lasts, and what the one who makes
    /// takes it to.
    share: f64,
    told_share: f64,
    slack: usize,
    late: usize,
    runtime: Runtime,
    knob: f64,
    plan: Plan,
    made: Vec<Made>,
    moved: bool,
    /// When the one who makes is next free, in samples.
    free: f64,
    /// On their way, with when they arrive.
    told: Vec<(f64, Told)>,
    said: Vec<(f64, (usize, usize, u32))>,
    /// The output's own.
    heard: Heard,
    sides: [Vec<f32>; 2],
    who: [Vec<usize>; 2],
    played: Vec<Sample>,
    /// At which samples heard it went over to the other side.
    overs: Vec<usize>,
    /// How many samples of time the output has played or been silent.
    now: usize,
    first: Option<usize>,
}

impl Bench {
    fn new(length: usize, share: f64) -> Self {
        let runtime = clipper();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let late = (WAY * 2.0) as usize + BLOCK * (2 + share.ceil() as usize);
        Self {
            length,
            input: signal(length),
            share,
            told_share: share,
            slack: 2 * BLOCK,
            late,
            plan: Plan::new(length, 0, runtime.weighs()),
            runtime,
            knob: 0.3,
            made: Vec::new(),
            moved: false,
            free: 0.0,
            told: Vec::new(),
            said: Vec::new(),
            heard: Heard::new(length),
            sides: [vec![0.0; length], vec![0.0; length]],
            who: [vec![usize::MAX; length], vec![usize::MAX; length]],
            played: Vec::new(),
            overs: Vec::new(),
            now: 0,
            first: None,
        }
    }

    /// The one who makes, until `until`.
    fn makes(&mut self, until: f64) {
        while self.free <= until {
            let at = self.free;
            // What the output said that has arrived.
            let arrived = self.said.iter().rposition(|(when, _)| *when <= at);
            if let Some(last) = arrived {
                let (_, (side, place, seen)) = self.said[last];
                self.plan.heard(side, place, seen);
                self.said.drain(..=last);
            }
            let Step {
                copy,
                ask,
                moved,
                level,
                knobs,
                make,
            } = self
                .plan
                .next(self.told_share, self.slack, self.late, &mut self.runtime);
            assert_eq!(level.is_some(), moved.is_some() && level.is_some());
            if let Some((from, to)) = copy {
                self.told.push((at + WAY, Told::Copy(from, to)));
            }
            if let Some(ask) = ask {
                self.told.push((at + WAY, Told::Ask(ask)));
            }
            if moved.is_some() {
                self.moved = true;
            }
            if knobs {
                self.runtime.set(0, self.knob);
            }
            let Some((side, place)) = make else {
                self.free += 16.0;
                continue;
            };
            if let Some(moved) = moved {
                assert_eq!(moved, place);
            }
            let into: Vec<f64> = (0..BLOCK)
                .map(|n| self.input[(place + n) % self.length])
                .collect();
            let mut out = vec![0.0; BLOCK];
            self.runtime.process(&into, &mut out);
            let end = self.plan.made(BLOCK, &self.runtime, 0.0);
            self.made.push(Made {
                at: place,
                knob: self.knob,
                moved: std::mem::take(&mut self.moved),
                end: self.runtime.clone(),
            });
            #[allow(clippy::cast_precision_loss)]
            let took = self.share * BLOCK as f64;
            self.free += took;
            #[allow(clippy::cast_possible_truncation)]
            self.told.push((
                self.free + WAY,
                Told::Wrote {
                    side,
                    at: place,
                    samples: out.iter().map(|volt| *volt as f32).collect(),
                    block: self.made.len() - 1,
                    end,
                },
            ));
        }
    }

    /// The output plays one block, of what it was told by now.
    fn plays(&mut self) {
        #[allow(clippy::cast_precision_loss)]
        let at = self.now as f64;
        let mut later = Vec::new();
        for (when, told) in self.told.drain(..) {
            if when > at {
                later.push((when, told));
                continue;
            }
            match told {
                Told::Copy(from, to) => {
                    let (sides, who) = (self.sides[from].clone(), self.who[from].clone());
                    self.sides[to] = sides;
                    self.who[to] = who;
                    self.heard.ends(to, usize::MAX);
                }
                Told::Wrote {
                    side,
                    at,
                    samples,
                    block,
                    end,
                } => {
                    for (n, sample) in samples.iter().enumerate() {
                        self.sides[side][(at + n) % self.length] = *sample;
                        self.who[side][(at + n) % self.length] = block;
                    }
                    self.heard.ends(side, end);
                }
                Told::Ask(ask) => self.heard.ask(ask),
            }
        }
        self.told = later;
        for _ in 0..BLOCK {
            let was = self.heard.side();
            let steps = self.heard.steps();
            let mut one = [0.0_f32];
            let sides = &self.sides;
            self.heard.pull(&mut one, |side, at| sides[side][at]);
            let side = self.heard.side();
            if side == NONE {
                continue;
            }
            let place = (self.heard.at() + self.length - 1) % self.length;
            if was != side {
                if was == NONE {
                    self.first = Some(self.now);
                } else {
                    let before = self.played.last().unwrap();
                    assert_eq!((before.at + 1) % self.length, place);
                    self.overs.push(self.played.len());
                }
            }
            self.played.push(Sample {
                side,
                at: place,
                block: self.who[side][place],
                there: self.sides[side][place],
                value: one[0],
                step: self.heard.steps() != steps,
            });
        }
        self.now += BLOCK;
        self.said.push((
            at + WAY,
            (self.heard.side(), self.heard.at(), self.heard.seen()),
        ));
    }

    /// Both, for so many samples of time.
    fn runs(&mut self, samples: usize) {
        let until = self.now + samples;
        while self.now < until {
            #[allow(clippy::cast_precision_loss)]
            self.makes(self.now as f64);
            self.plays();
        }
    }

    fn turn(&mut self, knob: f64) {
        self.knob = knob;
        self.plan.turned();
    }

    fn togo(&self) -> Option<usize> {
        self.plan.says(self.told_share, self.slack, self.late).togo
    }

    /// Where the first sample was heard that was made with the knob at
    /// `knob`, and whether the model was put back to make it.
    fn heard_at(&self, knob: f64) -> Option<(usize, bool)> {
        let block = self.made.iter().position(|made| made.knob == knob)?;
        let index = self
            .played
            .iter()
            .position(|played| played.block == block)?;
        Some((index, self.made[block].moved))
    }

    /// Holds what was heard from the first sample of a block on to what
    /// the model gives when it runs on from the block that made the
    /// sample heard before it, with the knob turned as it was for each
    /// block: sample for sample, for as long as what was heard is what
    /// the blocks after it made. Says for how many samples that was.
    /// `given` holds what was given; else what was there, which is not
    /// the same while a step from before is being taken out.
    fn same(&self, from: usize, given: bool) -> usize {
        let first = self.played[from];
        let mut block = first.block;
        assert_eq!(self.made[block].at, first.at, "a block begins there");
        let before = self.played[from - 1];
        assert_eq!(
            (
                (self.made[before.block].at + BLOCK) % self.length,
                before.at
            ),
            (first.at, (first.at + self.length - 1) % self.length),
            "the sample before was the last of a block"
        );
        let mut model = self.made[before.block].end.clone();
        let mut index = from;
        loop {
            let made = &self.made[block];
            model.set(0, made.knob);
            let into: Vec<f64> = (0..BLOCK)
                .map(|n| self.input[(made.at + n) % self.length])
                .collect();
            let mut out = vec![0.0; BLOCK];
            model.process(&into, &mut out);
            for (n, volt) in out.iter().enumerate() {
                let Some(played) = self.played.get(index) else {
                    return index - from;
                };
                if played.block != block || played.side != first.side {
                    return index - from;
                }
                assert_eq!(played.at, (made.at + n) % self.length);
                #[allow(clippy::cast_possible_truncation)]
                let volt = *volt as f32;
                let heard = if given { played.value } else { played.there };
                assert_eq!(
                    heard.to_bits(),
                    volt.to_bits(),
                    "{} samples on: {heard} heard, {volt} from the run",
                    index - from
                );
                index += 1;
            }
            block += 1;
            if block >= self.made.len() || self.made[block].moved {
                return index - from;
            }
        }
    }
}

/// A model a twentieth slower than the sound. The first sound comes
/// when enough is made for a round of it, not when the round is whole;
/// a knob turned is heard after a fraction of the round, where it was a
/// round and a twentieth; and from there it is the model's own run for
/// a whole round and more. Wherever in the round the knob is turned.
#[test]
fn a_knob_turned_is_heard_soon_and_is_the_model_s_own_run_from_there() {
    let length = 9437;
    let mut back = 0;
    for part in 0..8 {
        let mut bench = Bench::new(length, 1.05);
        bench.runs(4 * length + part * length / 8);
        let first = bench.first.expect("something is heard");
        assert!(first < length / 4, "first heard after {first} samples");
        // Two rounds are made and no more, and what is heard is of them.
        assert_eq!(bench.made.len(), (2 * length).div_ceil(BLOCK));
        assert_eq!(bench.togo(), None);
        assert!(bench.overs.is_empty());
        let said = bench.plan.says(bench.share, bench.slack, bench.late).delay;
        assert!(said < length / 4, "{said}");

        let turned = bench.played.len();
        bench.turn(0.9);
        bench.runs(BLOCK);
        assert!(bench.togo().is_some());
        bench.runs(4 * length);
        let (index, moved) = bench.heard_at(0.9).expect("the knob is heard");
        assert_eq!(bench.overs.len(), usize::from(moved));
        back += usize::from(moved);
        let after = index - turned;
        // As late as it was said, to within how far apart states are
        // kept and the blocks either side.
        assert!(
            after <= said + length / 16 && after + length / 16 >= said,
            "heard after {after} samples, said {said}"
        );
        let same = bench.same(index, true);
        assert!(same >= length, "the model's own run for {same} samples");
        assert_eq!(bench.togo(), None);
        eprintln!(
            "turned at {turned}: heard {after} samples after, said {said}; put back: {moved}; the same for {same}"
        );
    }
    // Nearly everywhere the model is put back for it.
    assert!(back >= 5, "{back}");
}

/// A model two and a half times slower than the sound: a knob is heard
/// when enough is made for a round, which is sooner than the round
/// made whole, and from there it is the model's own run for the round.
#[test]
fn a_model_far_slower_than_the_sound_is_its_own_run_too() {
    let length = 5003;
    for (share, part) in [
        (2.5, 0),
        (2.5, 3),
        (1.004, 1),
        (1.004, 6),
        (0.97, 2),
        (1.3, 5),
    ] {
        let mut bench = Bench::new(length, share);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let whole = (2.2 * share * length as f64) as usize + 2 * length;
        bench.runs(whole + part * length / 8);
        assert_eq!(bench.togo(), None);
        let said = bench.plan.says(bench.share, bench.slack, bench.late).delay;
        let turned = bench.played.len();
        bench.turn(0.8);
        bench.runs(2 * whole);
        let (index, moved) = bench.heard_at(0.8).expect("the knob is heard");
        let after = index - turned;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let was = (share * length as f64) as usize;
        assert!(
            after <= said + length / 8 && after + length / 8 >= said,
            "{share}: heard after {after} samples, said {said}"
        );
        assert!(
            after < was.max(length),
            "{share}: {after} samples, was {was}"
        );
        let same = bench.same(index, true);
        assert!(
            same >= length,
            "{share}: the model's own run for {same} samples"
        );
        assert_eq!(bench.togo(), None);
        eprintln!(
            "{share}: heard {after} samples after, said {said}, was {was}; put back: {moved}; the same for {same}"
        );
    }
}

/// Knobs turned again and again, at any moment, on models of any pace:
/// wherever what is heard goes over to where a model was put back, it
/// is that model's own run from the sample before; what is given is
/// what was made but where a step is being taken out, and a step is
/// only where what is heard overtook what is made; and when the knobs
/// are left alone, what is heard comes to be the knobs as they are, a
/// whole round of them.
#[test]
fn knobs_turned_at_any_moment_are_each_the_model_s_own_run() {
    let length = 4099;
    let mut seed = 20_261_230;
    let mut held = 0;
    // The last two are slower than they are taken to be: what is heard
    // then overtakes what is made within the round.
    for (share, told) in [
        (0.97, 0.97),
        (1.004, 1.004),
        (1.05, 1.05),
        (1.3, 1.3),
        (2.5, 2.5),
        (1.02, 1.02),
        (1.6, 1.6),
        (1.25, 1.05),
        (1.1, 0.9),
    ] {
        let mut bench = Bench::new(length, share);
        bench.told_share = told;
        bench.runs(length);
        let mut knob = 0.3;
        for turn in 0..14 {
            // Soon after the last, or a round and more after it.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let wait = if turn % 3 == 0 {
                (random(&mut seed) * 2.5 * share * length as f64) as usize
            } else {
                (random(&mut seed) * 0.3 * length as f64) as usize
            };
            bench.runs(wait / BLOCK * BLOCK + BLOCK);
            knob = 0.05 + 0.9 * random(&mut seed);
            bench.turn(knob);
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        bench.runs((6.0 * share * length as f64) as usize + 4 * length);
        // What is given is what was made, but for the samples after a
        // step. Wherever what is heard comes to where a model was put
        // back, going over or on the side it is on, it is that model's
        // own run from the sample before. Otherwise it goes from a
        // block to the next; and where it does neither, a step is
        // taken out, unless the knobs are the same either side.
        let mut last = None;
        let mut steps = 0;
        for (index, played) in bench.played.iter().enumerate().skip(1) {
            let before = bench.played[index - 1];
            // Where nothing was made yet there is nothing: what is
            // heard can only get there the first time round, and by
            // overtaking what is made.
            if played.block == usize::MAX || before.block == usize::MAX {
                assert!(
                    played.step || before.block == usize::MAX,
                    "{share}: no step at {index}"
                );
                if played.step {
                    last = Some(index);
                }
                assert!(index < 3 * length, "{share}: nothing at {index}");
                continue;
            }
            let made = &bench.made[played.block];
            let next =
                played.block == before.block || (played.block == before.block + 1 && !made.moved);
            let begins = played.block != before.block && made.moved && played.at == made.at;
            if played.step {
                assert!(!next, "{share}: a step at {index}");
                last = Some(index);
                steps += 1;
            } else if begins {
                held += usize::from(bench.same(index, false) >= length);
            } else if !next {
                assert_eq!(
                    made.knob.to_bits(),
                    bench.made[before.block].knob.to_bits(),
                    "{share}: no step at {index}"
                );
            }
            if last.is_none_or(|last| index - last >= FADE) {
                assert_eq!(
                    played.value.to_bits(),
                    played.there.to_bits(),
                    "{share}: at {index}"
                );
            }
        }
        // The knobs as they are, a whole round of them, and no more is
        // made.
        assert_eq!(bench.togo(), None, "{share}");
        let made = bench.made.len();
        bench.runs(2 * length);
        assert_eq!(bench.made.len(), made, "{share}");
        let round = &bench.played[bench.played.len() - length..];
        assert!(
            round
                .iter()
                .all(|played| bench.made[played.block].knob == knob),
            "{share}"
        );
        eprintln!(
            "{share}: went over {} times, {steps} steps, {} blocks",
            bench.overs.len(),
            made
        );
    }
    assert!(held >= 9, "{held}");
}

/// Another circuit in the place of the one that plays: what is heard
/// goes over to it at a place ahead, the step taken out, and is then
/// that circuit's.
#[test]
fn another_circuit_is_gone_over_to_with_the_step_taken_out() {
    let length = 4099;
    let mut bench = Bench::new(length, 1.1);
    bench.runs(5 * length);
    let before = bench.made.len();
    let steps = bench.heard.steps();
    bench.runtime = clipper();
    bench.knob = 0.7;
    bench.runtime.set(0, 0.7);
    bench.runtime.settle();
    bench.plan.another();
    bench.runs(BLOCK);
    assert!(bench.togo().is_some());
    bench.runs(5 * length);
    assert_eq!(bench.overs.len(), 1);
    assert!(bench.overs[0] - 5 * length < length / 2);
    assert!(bench.heard.steps() > steps);
    assert_eq!(bench.togo(), None);
    let round = &bench.played[bench.played.len() - length..];
    assert!(round.iter().all(|played| played.block >= before));
    // And a knob of it turned is its own run again.
    bench.turn(0.2);
    bench.runs(5 * length);
    let (index, _) = bench.heard_at(0.2).expect("the knob is heard");
    assert!(bench.same(index, true) >= length);
}

/// A model that needs the whole round made before any of it can be
/// heard: one many times slower than the sound, or one whose blocks
/// stray so far that a round is no more than may be lost. The side it
/// is made on is left as it is, whole, until it is heard, so that a
/// knob turned is still the model's own run from where it was put
/// back, for the whole round.
#[test]
fn a_model_that_needs_the_whole_round_made_is_its_own_run_too() {
    let length = 12007;
    for (share, slack) in [
        (1.3, 2 * BLOCK),
        (1.3, 6000),
        (1.3, 9000),
        (1.3, 40_000),
        (6.0, 2 * BLOCK),
        (9.5, 3000),
    ] {
        let mut bench = Bench::new(length, share);
        bench.slack = slack;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let round = (share * length as f64) as usize;
        bench.runs(4 * round + 4 * length);
        assert_eq!(bench.togo(), None, "{share}, {slack}");
        let turned = bench.played.len();
        bench.turn(0.9);
        bench.runs(BLOCK);
        assert!(bench.togo().is_some(), "{share}, {slack}");
        bench.runs(4 * round + 4 * length);
        // Where it went over is where the knob is first heard.
        assert_eq!(bench.overs.len(), 1, "{share}, {slack}");
        let index = bench.overs[0];
        let knob = |index: usize| bench.made[bench.played[index].block].knob;
        assert!(
            knob(index - 1) != 0.9 && knob(index) == 0.9,
            "{share}, {slack}"
        );
        let same = bench.same(index, true);
        assert!(
            same >= length,
            "{share}, {slack}: the model's own run for {same} samples"
        );
        assert_eq!(bench.togo(), None, "{share}, {slack}");
        // And then the knobs as they are, all round.
        let last = &bench.played[bench.played.len() - length..];
        assert!(
            last.iter()
                .all(|played| bench.made[played.block].knob == 0.9),
            "{share}, {slack}"
        );
        eprintln!(
            "{share}, {slack}: heard {} samples after; the same for {same}",
            index - turned
        );
    }
}

/// A model that makes faster than it is taken to: its blocks strayed
/// before, or the computer has more time for it now. It comes round on
/// the side that is heard, and nothing it makes there is in front of
/// what is heard: the knob turned is the model's own run from where it
/// is first heard, for the whole round and on into the round after.
#[test]
fn a_model_faster_than_it_is_taken_to_be_makes_nothing_in_front_of_what_is_heard() {
    let length = 12007;
    for (takes, share, slack) in [
        (0.05, 1.3, 2 * BLOCK),
        (0.05, 1.02, 2 * BLOCK),
        (0.05, 1.3, 3000),
        (0.05, 1.3, 6000),
        (0.2, 1.3, 9000),
        (0.2, 1.3, 40_000),
        (0.5, 6.0, 2 * BLOCK),
        (0.9, 2.5, 1000),
    ] {
        let mut bench = Bench::new(length, share);
        bench.share = takes;
        bench.slack = slack;
        bench.runs(12 * length);
        assert_eq!(bench.togo(), None, "{takes}, {share}, {slack}");
        let turned = bench.played.len();
        bench.turn(0.9);
        bench.runs(12 * length);
        assert_eq!(bench.togo(), None, "{takes}, {share}, {slack}");
        let knob = |index: usize| bench.made[bench.played[index].block].knob;
        let index = (turned..bench.played.len())
            .find(|index| knob(*index) == 0.9)
            .expect("the knob is heard");
        let same = bench.same(index, true);
        assert!(
            same >= 2 * length,
            "{takes}, {share}, {slack}: the model's own run for {same} samples"
        );
        assert!(
            bench.played[index..].iter().all(|played| !played.step),
            "{takes}, {share}, {slack}"
        );
        eprintln!(
            "{takes} taken to be {share}, {slack}: heard {} samples after; the same for {same}",
            index - turned
        );
    }
}
