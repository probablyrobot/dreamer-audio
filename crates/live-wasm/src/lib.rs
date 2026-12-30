//! The live engine for an audio worklet: a WebAssembly module with a
//! handful of plain exports and no glue, so that a worklet can load it
//! with nothing but `WebAssembly.Instance`.
//!
//! The page and the module share the module's memory. The worklet asks
//! where to write (`live_model`, `live_input`), writes there, and calls
//! (`live_load`, `live_process`); it reads what came out where
//! `live_output` says. Everything is made when a model is loaded:
//! `live_process` allocates nothing.
//!
//! See `Cargo.toml` for why this one crate may say `unsafe`: only for
//! the attribute that keeps an export's name.

use std::cell::RefCell;

use daudio_live::round::{Ask, NONE, To};
use daudio_live::{Compiled, Ends, Heard, Pace, Plan, Runtime};

/// The most samples one call plays: a worklet's block is 128.
pub const MOST: usize = 4096;

struct Held {
    /// Where a model's bytes are written before it is loaded.
    model: Vec<u8>,
    input: Vec<f64>,
    output: Vec<f64>,
    /// What the solver did, as `live_solved` writes it.
    solved: [f64; 4],
    playing: Option<Runtime>,
    /// A copy of the model that plays, for blocks nobody hears: what a
    /// block takes now, where a round that is whole is played without
    /// the model (`trial_process`).
    trial: Option<Runtime>,
    spent: Vec<f64>,
    /// The two ends of what is played: what comes in made volts and
    /// metered, what goes out held under full scale.
    ends: Ends,
    /// What the ends saw, as `live_seen` writes it.
    seen: [f64; 4],
    /// What the blocks take, where the model is played ahead of the
    /// audio thread and whoever plays it says how long each took.
    pace: Pace,
    /// A signal's round worked out ahead (`daudio_live::round`): what
    /// whoever makes it does next, as `round_next` and `round_says`
    /// write it; and, where it is played, what is heard of it and its
    /// two sides.
    plan: Option<Plan>,
    step: [f64; 10],
    says: [f64; 3],
    heard: Option<Heard>,
    sides: [Vec<f32>; 2],
}

thread_local! {
    static HELD: RefCell<Held> = RefCell::new(Held {
        model: Vec::new(),
        input: vec![0.0; MOST],
        output: vec![0.0; MOST],
        solved: [0.0; 4],
        playing: None,
        trial: None,
        spent: vec![0.0; MOST],
        ends: Ends::new(48_000.0),
        seen: [0.0; 4],
        pace: Pace::new(128.0 / 48_000.0, None),
        plan: None,
        step: [-1.0; 10],
        says: [0.0; 3],
        heard: None,
        sides: [Vec::new(), Vec::new()],
    });
}

/// Starts over: no model, nothing held from before.
#[unsafe(no_mangle)]
pub extern "C" fn live_init() {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        held.model.clear();
        held.input.fill(0.0);
        held.output.fill(0.0);
        held.playing = None;
        held.trial = None;
        held.plan = None;
        held.heard = None;
    });
}

/// Room for a model of so many bytes; where to write them.
#[unsafe(no_mangle)]
pub extern "C" fn live_model(length: usize) -> *mut u8 {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        held.model.clear();
        held.model.resize(length.min(1 << 24), 0);
        held.model.as_mut_ptr()
    })
}

/// Loads the model that was written, in place of the one that plays:
/// 0, or a number for what is wrong with it. The one that plays stays
/// if the new one is refused. Every control stands where the model was
/// compiled; the capacitors start charged as the supplies charge them.
#[unsafe(no_mangle)]
pub extern "C" fn live_load() -> i32 {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        match Compiled::from_bytes(&held.model) {
            Ok(model) => {
                held.playing = Some(Runtime::new(model));
                held.trial = None;
                0
            }
            Err(_) => 1,
        }
    })
}

/// How many controls the model that plays has; -1 with none loaded.
#[unsafe(no_mangle)]
pub extern "C" fn live_controls() -> i32 {
    HELD.with(|held| {
        held.borrow().playing.as_ref().map_or(-1, |runtime| {
            i32::try_from(runtime.controls()).unwrap_or(i32::MAX)
        })
    })
}

/// Turns a control: it is followed over the next blocks.
#[unsafe(no_mangle)]
pub extern "C" fn live_set_param(control: usize, position: f64) {
    HELD.with(|held| {
        if let Some(runtime) = held.borrow_mut().playing.as_mut() {
            runtime.set(control, position);
        }
    });
}

/// Puts every control where it was set, with nothing followed: for a
/// model that takes the place of another whose knobs were turned.
#[unsafe(no_mangle)]
pub extern "C" fn live_settle() {
    HELD.with(|held| {
        if let Some(runtime) = held.borrow_mut().playing.as_mut() {
            runtime.settle();
            runtime.rest();
        }
    });
}

/// Where the samples that go in are written: `MOST` of 64 bits each.
#[unsafe(no_mangle)]
pub extern "C" fn live_input() -> *mut f64 {
    HELD.with(|held| held.borrow_mut().input.as_mut_ptr())
}

/// Where the samples that came out are read.
#[unsafe(no_mangle)]
pub extern "C" fn live_output() -> *const f64 {
    HELD.with(|held| held.borrow().output.as_ptr())
}

/// New ends for a stream of so many samples a second: the limiter
/// starts from rest and the meters from nothing.
#[unsafe(no_mangle)]
pub extern "C" fn live_ends(rate: f64) {
    HELD.with(|held| held.borrow_mut().ends = Ends::new(rate));
}

/// Makes so many samples of a sound input, written where what goes in
/// is written, the volts they stand for, `full_scale` volts being full
/// scale; and meters them.
#[unsafe(no_mangle)]
pub extern "C" fn live_take(frames: usize, full_scale: f64) {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let frames = frames.min(MOST);
        let Held { input, ends, .. } = &mut *held;
        ends.take(&mut input[..frames], full_scale);
    });
}

/// Makes so many volts that came out samples of full scale where they
/// lie, `scale` volts being full scale, through the limiter: none of
/// them is over its ceiling. There is no way to a sound output but
/// this.
#[unsafe(no_mangle)]
pub extern "C" fn live_give(frames: usize, scale: f64) {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let frames = frames.min(MOST);
        let Held { output, ends, .. } = &mut *held;
        ends.give(&mut output[..frames], scale);
    });
}

/// What the ends saw since this was last asked, where four numbers of
/// 64 bits are read: the largest sample that came in and that went
/// out, of full scale, how many came in at full scale, and how many
/// the limiter made smaller.
#[unsafe(no_mangle)]
pub extern "C" fn live_seen() -> *const f64 {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let seen = held.ends.read();
        #[allow(clippy::cast_precision_loss)]
        {
            held.seen = [
                seen.in_peak,
                seen.out_peak,
                seen.in_clipped as f64,
                seen.limited as f64,
            ];
        }
        held.seen.as_ptr()
    })
}

/// Plays so many samples of what was written. With no model loaded
/// what comes out is nothing. Answers how many were played.
#[unsafe(no_mangle)]
pub extern "C" fn live_process(frames: usize) -> usize {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let frames = frames.min(MOST);
        let Held {
            input,
            output,
            playing,
            ..
        } = &mut *held;
        match playing {
            Some(runtime) => runtime.process(&input[..frames], &mut output[..frames]),
            None => output[..frames].fill(0.0),
        }
        frames
    })
}

/// Plays so many samples of what was written through a copy of the
/// model that plays, as the model is when the copy is first asked for,
/// and keeps nothing of what comes out: for whoever wants to know what
/// a block takes now without the model that plays moving on. Answers
/// how many were played. `trial_end` lets the copy go: the next is of
/// the model as it is then.
#[unsafe(no_mangle)]
pub extern "C" fn trial_process(frames: usize) -> usize {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let frames = frames.min(MOST);
        let Held {
            input,
            spent,
            playing,
            trial,
            ..
        } = &mut *held;
        if trial.is_none() {
            trial.clone_from(playing);
        }
        if let Some(runtime) = trial {
            runtime.process(&input[..frames], &mut spent[..frames]);
        }
        frames
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn trial_end() {
    HELD.with(|held| held.borrow_mut().trial = None);
}

/// How many times a sample the model that plays steps, and how many
/// samples later a sound comes out than it went in; -1 with none loaded.
#[unsafe(no_mangle)]
pub extern "C" fn live_over() -> i32 {
    HELD.with(|held| {
        held.borrow().playing.as_ref().map_or(-1, |runtime| {
            i32::try_from(runtime.model().over).unwrap_or(i32::MAX)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn live_delay() -> i32 {
    HELD.with(|held| {
        held.borrow().playing.as_ref().map_or(-1, |runtime| {
            i32::try_from(runtime.delay()).unwrap_or(i32::MAX)
        })
    })
}

/// What the solver of the devices' equations did since this was last
/// asked, where four numbers of 64 bits are read: the steps of the
/// model in which devices were solved, the solver's steps in all, the
/// most for one step of the model, and the steps it had no answer for.
#[unsafe(no_mangle)]
pub extern "C" fn live_solved() -> *const f64 {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let solved = held
            .playing
            .as_mut()
            .map(Runtime::solved)
            .unwrap_or_default();
        #[allow(clippy::cast_precision_loss)]
        {
            held.solved = [
                solved.steps as f64,
                solved.iterations as f64,
                f64::from(solved.worst),
                solved.held as f64,
            ];
        }
        held.solved.as_ptr()
    })
}

/// The pace of a model that is played ahead of the audio thread
/// (`daudio_live::ahead`): begun anew for blocks that last so many
/// seconds, `before` what one took before any was played, or a number
/// that is none where that is not known.
#[unsafe(no_mangle)]
pub extern "C" fn pace_new(lasts: f64, before: f64) {
    HELD.with(|held| {
        held.borrow_mut().pace = Pace::new(lasts, Some(before).filter(|took| took.is_finite()));
    });
}

/// A block took so many seconds. 1 where that ended a window of them.
#[unsafe(no_mangle)]
pub extern "C" fn pace_took(seconds: f64) -> i32 {
    HELD.with(|held| i32::from(held.borrow_mut().pace.took(seconds)))
}

/// The share of what a block lasts that one takes on average, and the
/// mean itself in seconds.
#[unsafe(no_mangle)]
pub extern "C" fn pace_share() -> f64 {
    HELD.with(|held| held.borrow().pace.share())
}

#[unsafe(no_mangle)]
pub extern "C" fn pace_mean() -> f64 {
    HELD.with(|held| held.borrow().pace.mean())
}

/// 1 where the model is slower than the sound, and 1 where one that was
/// keeps up again: each said steadily, not by one second of blocks.
#[unsafe(no_mangle)]
pub extern "C" fn pace_slow() -> i32 {
    HELD.with(|held| i32::from(held.borrow().pace.slow()))
}

#[unsafe(no_mangle)]
pub extern "C" fn pace_keeps() -> i32 {
    HELD.with(|held| i32::from(held.borrow().pace.keeps()))
}

/// 1 where the last window of blocks left the time spare that a model
/// which keeps up leaves.
#[unsafe(no_mangle)]
pub extern "C" fn pace_spare() -> i32 {
    HELD.with(|held| i32::from(held.borrow().pace.spare()))
}

/// The least and the most a second of blocks took of what it lasts,
/// over the last few: one number for each (`pace_most` the most), -1
/// until a second of them was measured.
#[unsafe(no_mangle)]
pub extern "C" fn pace_least() -> f64 {
    HELD.with(|held| held.borrow().pace.swing().map_or(-1.0, |(least, _)| least))
}

#[unsafe(no_mangle)]
pub extern "C" fn pace_most() -> f64 {
    HELD.with(|held| held.borrow().pace.swing().map_or(-1.0, |(_, most)| most))
}

/// How many blocks a second of them is, as the pace counts one.
#[unsafe(no_mangle)]
pub extern "C" fn pace_window() -> u32 {
    HELD.with(|held| held.borrow().pace.window())
}

/// How many seconds of what is made should wait before it is heard.
#[unsafe(no_mangle)]
pub extern "C" fn pace_depth() -> f64 {
    HELD.with(|held| held.borrow().pace.depth())
}

/// Too little was waiting: twice as much waits from here on.
#[unsafe(no_mangle)]
pub extern "C" fn pace_dry() {
    HELD.with(|held| held.borrow_mut().pace.dry());
}

/// 1 where no more can wait than does, and 1 where a whole window of
/// blocks was measured.
#[unsafe(no_mangle)]
pub extern "C" fn pace_deepest() -> i32 {
    HELD.with(|held| i32::from(held.borrow().pace.deepest()))
}

#[unsafe(no_mangle)]
pub extern "C" fn pace_measured() -> i32 {
    HELD.with(|held| i32::from(held.borrow().pace.measured()))
}

/// A number that stands for none, as a place or a side is given and
/// taken here.
#[allow(clippy::cast_precision_loss)]
fn number(of: Option<usize>) -> f64 {
    of.map_or(-1.0, |of| of as f64)
}

/// The round of a signal that goes round through a model slower than
/// the sound, worked out ahead (`daudio_live::round`), for whoever
/// makes it: begun for a round of so many samples whose next is at
/// `at`, with the model that is loaded.
#[unsafe(no_mangle)]
pub extern "C" fn round_new(length: usize, at: usize) {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        held.plan = held
            .playing
            .as_ref()
            .map(|runtime| Plan::new(length, at, runtime.weighs()));
    });
}

/// No round is worked out any more.
#[unsafe(no_mangle)]
pub extern "C" fn round_end() {
    HELD.with(|held| held.borrow_mut().plan = None);
}

/// 1 where the round is whole with the knobs as they are, and nothing
/// more is made of it.
#[unsafe(no_mangle)]
pub extern "C" fn round_whole() -> i32 {
    HELD.with(|held| i32::from(held.borrow().plan.as_ref().is_some_and(Plan::whole)))
}

/// What the output said: the side it is on (2 for none), where in the
/// round, and the last it was asked that it has taken.
#[unsafe(no_mangle)]
pub extern "C" fn round_heard(side: usize, at: usize, seen: u32) {
    HELD.with(|held| {
        if let Some(plan) = held.borrow_mut().plan.as_mut() {
            plan.heard(side, at, seen);
        }
    });
}

/// A knob turned; and the model is another.
#[unsafe(no_mangle)]
pub extern "C" fn round_turned() {
    HELD.with(|held| {
        if let Some(plan) = held.borrow_mut().plan.as_mut() {
            plan.turned();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn round_another() {
    HELD.with(|held| {
        if let Some(plan) = held.borrow_mut().plan.as_mut() {
            plan.another();
        }
    });
}

/// What is to be done next, with the pace as it is told
/// (`pace_share`, `pace_behind`), in this order. Ten numbers, -1 for
/// what is not to be done: the side to copy and the side to make a copy
/// of it; what the output is asked, by its number, with the side to go
/// over to (-1: not to go over), the place, and 1 where the step there
/// is to be taken out; the place the model was put back to, or is at
/// now that it is another; 1 where the knobs as they are go to the
/// model; the side and the place a block is made for.
#[unsafe(no_mangle)]
pub extern "C" fn round_next(share: f64, slack: usize, late: usize) -> *const f64 {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let held = &mut *held;
        held.step = [-1.0; 10];
        if let (Some(plan), Some(runtime)) = (held.plan.as_mut(), held.playing.as_mut()) {
            let step = plan.next(share, slack, late, runtime);
            if let Some((from, to)) = step.copy {
                held.step[0] = number(Some(from));
                held.step[1] = number(Some(to));
            }
            if let Some(ask) = step.ask {
                held.step[2] = f64::from(ask.serial);
                if let Some(to) = ask.to {
                    held.step[3] = number(Some(to.side));
                    held.step[4] = number(Some(to.from));
                    held.step[5] = f64::from(u8::from(to.soft));
                }
            }
            held.step[6] = number(step.moved);
            held.step[7] = if step.knobs { 1.0 } else { -1.0 };
            if let Some((side, at)) = step.make {
                held.step[8] = number(Some(side));
                held.step[9] = number(Some(at));
            }
        }
        held.step.as_ptr()
    })
}

/// So many samples were made where `round_next` said. Where the side's
/// next goes, for the output, or -1 where the round is whole and
/// nothing more is made of it.
#[unsafe(no_mangle)]
pub extern "C" fn round_made(frames: usize) -> f64 {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let held = &mut *held;
        match (held.plan.as_mut(), held.playing.as_ref()) {
            (Some(plan), Some(runtime)) => {
                number(Some(plan.made(frames, runtime, 0.0)).filter(|end| *end != usize::MAX))
            }
            _ => -1.0,
        }
    })
}

/// What is to be said of the round: 1 where anything of it is heard;
/// how many samples it is until what is heard is the knobs as they
/// are, or -1 where it is; and how many samples after a knob is turned
/// it would be heard.
#[unsafe(no_mangle)]
pub extern "C" fn round_says(share: f64, slack: usize, late: usize) -> *const f64 {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        if let Some(says) = held.plan.as_ref().map(|plan| plan.says(share, slack, late)) {
            held.says = [
                f64::from(u8::from(says.sounding)),
                number(says.togo),
                number(Some(says.delay)),
            ];
        }
        held.says.as_ptr()
    })
}

/// How many seconds a stretch of blocks may fall behind what their
/// mean says.
#[unsafe(no_mangle)]
pub extern "C" fn pace_behind() -> f64 {
    HELD.with(|held| held.borrow().pace.behind())
}

/// A round as the output plays it: two sides of so many samples, and
/// nothing heard yet.
#[unsafe(no_mangle)]
pub extern "C" fn heard_new(length: usize) {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        held.heard = Some(Heard::new(length));
        held.sides = [vec![0.0; length.max(1)], vec![0.0; length.max(1)]];
    });
}

/// No round is played any more.
#[unsafe(no_mangle)]
pub extern "C" fn heard_end() {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        held.heard = None;
        held.sides = [Vec::new(), Vec::new()];
    });
}

/// Where a side's samples are, to be written as they are made.
#[unsafe(no_mangle)]
pub extern "C" fn heard_side(side: usize) -> *mut f32 {
    HELD.with(|held| {
        held.borrow_mut()
            .sides
            .get_mut(side)
            .map_or(std::ptr::null_mut(), |side| side.as_mut_ptr())
    })
}

/// One side is made a copy of the other.
#[unsafe(no_mangle)]
pub extern "C" fn heard_copy(from: usize, to: usize) {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let held = &mut *held;
        if from < 2 && to < 2 && from != to {
            let (first, second) = held.sides.split_at_mut(1);
            let (from, into) = if from == 0 {
                (&first[0], &mut second[0])
            } else {
                (&second[0], &mut first[0])
            };
            into.copy_from_slice(from);
            if let Some(heard) = held.heard.as_mut() {
                heard.ends(to, usize::MAX);
            }
        }
    });
}

/// Where what one run made of a side ends now: -1 where the side is
/// whole and nothing more is made of it.
#[unsafe(no_mangle)]
pub extern "C" fn heard_ends(side: usize, at: f64) {
    HELD.with(|held| {
        if let Some(heard) = held.borrow_mut().heard.as_mut() {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            heard.ends(side, if at < 0.0 { usize::MAX } else { at as usize });
        }
    });
}

/// The output is asked, by the number of what is asked: to go over to
/// a side at a place, with the step there taken out where `soft` is 1,
/// or not to go over (a side of -1).
#[unsafe(no_mangle)]
pub extern "C" fn heard_ask(serial: u32, side: i32, from: usize, soft: i32) {
    HELD.with(|held| {
        if let Some(heard) = held.borrow_mut().heard.as_mut() {
            heard.ask(Ask {
                serial,
                to: usize::try_from(side).ok().map(|side| To {
                    side,
                    from,
                    soft: soft == 1,
                }),
            });
        }
    });
}

/// The next samples of what is heard of the round, where `live_output`
/// says: silence where nothing is heard yet.
#[unsafe(no_mangle)]
pub extern "C" fn heard_pull(frames: usize) {
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let held = &mut *held;
        let frames = frames.min(MOST);
        let sides = &held.sides;
        match held.heard.as_mut() {
            Some(heard) => heard.pull(&mut held.output[..frames], |side, at| sides[side][at]),
            None => held.output[..frames].fill(0.0),
        }
    });
}

/// The side it is on (2 for none), where in the round its next sample
/// is, the last it was asked that it has taken, and how many steps in
/// what was heard it has taken out.
#[unsafe(no_mangle)]
pub extern "C" fn heard_on() -> usize {
    HELD.with(|held| held.borrow().heard.as_ref().map_or(NONE, Heard::side))
}

#[unsafe(no_mangle)]
pub extern "C" fn heard_at() -> usize {
    HELD.with(|held| held.borrow().heard.as_ref().map_or(0, Heard::at))
}

#[unsafe(no_mangle)]
pub extern "C" fn heard_seen() -> u32 {
    HELD.with(|held| held.borrow().heard.as_ref().map_or(0, Heard::seen))
}

#[unsafe(no_mangle)]
pub extern "C" fn heard_steps() -> f64 {
    HELD.with(|held| {
        #[allow(clippy::cast_precision_loss)]
        held.borrow()
            .heard
            .as_ref()
            .map_or(0.0, |heard| heard.steps() as f64)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use daudio_live::{Deck, Hints, Wanted, compile};

    /// The exports, called as a worklet calls them, play what the
    /// runtime plays.
    #[test]
    fn the_exports_load_a_model_and_play_it() {
        let deck = Deck::read(
            "V_in in 0 DC 0 AC 1\nR1 in out 1e4\nR2 out 0 1e4\nC1 out 0 1e-9\nD1 out 0 DA\n\
             .model DA D(IS=2.5n N=1.75)\n",
            &Hints {
                input: "V_in",
                ..Hints::default()
            },
        );
        let model = compile(
            &deck,
            &Wanted {
                rate: 48_000.0,
                over: 2,
                output: "out".to_owned(),
                knobs: vec![],
            },
        )
        .unwrap();
        live_init();
        assert_eq!(live_controls(), -1);
        assert_eq!(live_process(128), 128);
        let bytes = model.to_bytes();
        live_model(bytes.len());
        HELD.with(|held| held.borrow_mut().model.copy_from_slice(&bytes));
        assert_eq!(live_load(), 0);
        assert_eq!(live_controls(), 0);
        HELD.with(|held| held.borrow_mut().input[..128].fill(1.0));
        assert_eq!(live_process(128), 128);
        // A steady volt through two equal resistors comes to half,
        // less what the diode across the second takes: 0.5 V less
        // 5 kOhm times 2.5 nA (e^(v / 1.75 VT) - 1), which comes to 0.4046 V.
        let last = HELD.with(|held| held.borrow().output[127]);
        assert!((last - 0.4046).abs() < 1e-3, "{last}");
        assert_eq!((live_over(), live_delay()), (2, 31));
        // The solver was asked at each of the 256 steps, and says so
        // once.
        let solved = HELD.with(|held| {
            live_solved();
            held.borrow().solved
        });
        assert!(
            solved[0] == 256.0 && solved[1] >= 1.0 && solved[3] == 0.0,
            "{solved:?}"
        );
        assert!(HELD.with(|held| {
            live_solved();
            held.borrow().solved[0] == 0.0
        }));
        // Bytes that are no model are refused, and the one that plays stays.
        live_model(3);
        assert_eq!(live_load(), 1);
        assert_eq!(live_controls(), 0);
    }
}
