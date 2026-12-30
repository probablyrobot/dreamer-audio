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

use daudio_live::{Compiled, Ends, Pace, Runtime};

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
    /// The two ends of what is played: what comes in made volts and
    /// metered, what goes out held under full scale.
    ends: Ends,
    /// What the ends saw, as `live_seen` writes it.
    seen: [f64; 4],
    /// What the blocks take, where the model is played ahead of the
    /// audio thread and whoever plays it says how long each took.
    pace: Pace,
}

thread_local! {
    static HELD: RefCell<Held> = RefCell::new(Held {
        model: Vec::new(),
        input: vec![0.0; MOST],
        output: vec![0.0; MOST],
        solved: [0.0; 4],
        playing: None,
        ends: Ends::new(48_000.0),
        seen: [0.0; 4],
        pace: Pace::new(128.0 / 48_000.0, None),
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
