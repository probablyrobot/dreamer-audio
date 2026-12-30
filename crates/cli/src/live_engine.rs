//! The native live engine: `daudio live engine`, a process the backend
//! starts and watches (`crates/server/src/live_native.rs`). It plays a
//! signal through a compiled circuit in this computer's audio callback:
//! the same runtime the analysis pane's worklet runs, with no browser
//! between it and the sound output.
//!
//! It is told what to do on its standard input and says how it is doing
//! on its standard output, a line of JSON at a time, and stops when the
//! input ends: a backend that goes takes it along.
//!
//! ```text
//! load RATE SCALE MODEL-BYTES INPUT-BYTES POSITIONS..   then the bytes
//! swap MODEL-BYTES POSITIONS..                          then the bytes
//! set CONTROL POSITION
//! listen FULL-SCALE CHANNEL [DEVICE]    a sound input in the signal's place
//! latency N                             time the round trip; N comes back
//! record                                keep what goes in and comes out
//! keep FILE                             stop, and write it there
//! play | stop | quit
//! ```
//!
//! The circuit is not played in the audio callback. A thread of the
//! engine's makes its sound, a block at a time, into a line of samples,
//! and the callback only takes from the line: a block that takes most
//! of the time it lasts, or now and then longer, is then no gap, and a
//! sound output that wants its samples well before a block is over has
//! them. What is heard is later by what waits in the line, which is as
//! long as the blocks were measured to need (`daudio_live::ahead`) and
//! is said.
//!
//! A circuit whose blocks take longer than they last on average cannot
//! be kept up with by any line. Where a signal goes round through it,
//! the signal's round is worked out ahead and what is heard is read
//! from it, behind where it is made (`daudio_live::round`, which says
//! what to make next and reads what is heard). A knob turned is heard
//! when enough is made from a place a little ahead of what is heard,
//! where the circuit is put back to the state it had there; until then
//! what is heard is said to be the knobs as they were. Where a sound
//! input goes through it, nothing can be worked out ahead: nothing is
//! played, and that is said.
//!
//! The thread that makes takes a new circuit only if the door to it is
//! open that instant (`try_lock`), reads knobs from atomics, and counts
//! its own time; the callback locks nothing it could wait for and
//! allocates nothing.
//!
//! A sound input has a callback of its own, which only writes what
//! comes into a ring; the output's callback reads it from there. What
//! goes to the sound output goes through the limiter
//! (`daudio_live::Ends`), which no command turns off.

use std::io::{BufRead, Read, Write};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use daudio_dsp::delay;
use daudio_live::round::{Ask, Heard, NONE, Plan, To};
use daudio_live::{CEILING, Compiled, Ends, KNOBS, Pace, Runtime};
use serde_json::json;

/// The most samples the runtime is given at once.
const MOST: usize = 4096;
/// A block of the engine that plays into nothing.
const BLOCK: usize = 128;
/// How many samples the line from what makes the sound to the output
/// holds: more than the longest it is made (`daudio_live::DEEPEST`) at
/// any rate that is played.
const LINE: usize = 1 << 19;
/// How many samples the ring between the input and the output holds.
const RING: usize = 1 << 15;
/// How much the input may be ahead before the oldest of it is dropped,
/// in samples.
const AHEAD: usize = 4096;
/// How loud the probe of a round trip is, of full scale: 12 dB under it.
const PROBED: f32 = 0.25;
/// How long is listened for the probe, in seconds: a round trip longer
/// than this is not found.
const LISTENED: f64 = 0.5;
/// The most that is recorded, in seconds (`daudio_core::live::RECORDED`).
const RECORDED: f64 = daudio_core::live::RECORDED;
/// The stand-in for a cable where nothing is played into (`none`): the
/// probe comes back after so many samples, half as loud, over a 220 Hz
/// sine at a twentieth of full scale.
const CABLE: usize = 480;
const HUM: (f64, f64) = (220.0, 0.05);

/// What comes in, from the input's callback to the output's: one writes
/// and one reads, and neither waits.
struct Ring {
    held: Vec<AtomicU32>,
    wrote: AtomicUsize,
}

impl Ring {
    fn new() -> Self {
        Self {
            held: (0..RING).map(|_| AtomicU32::new(0)).collect(),
            wrote: AtomicUsize::new(0),
        }
    }

    /// The writer's: one more sample.
    fn push(&self, sample: f32) {
        let at = self.wrote.load(Ordering::Relaxed);
        self.held[at % RING].store(sample.to_bits(), Ordering::Relaxed);
        self.wrote.store(at.wrapping_add(1), Ordering::Release);
    }
}

/// The reader's side of a ring.
struct Reader {
    ring: Arc<Ring>,
    read: usize,
    /// Whether it has started: before that silence is read, and it
    /// starts with a little in hand.
    primed: bool,
}

impl Reader {
    /// The next samples that came in, of full scale. Says whether the
    /// input was out of step: too little was ready, and silence stands
    /// for it, or far too much, and the oldest was dropped.
    fn pull(&mut self, into: &mut [f64]) -> bool {
        let wrote = self.ring.wrote.load(Ordering::Acquire);
        let wanted = into.len();
        // In hand at a start: half a block, so that a callback that
        // comes a little early finds enough.
        let margin = (wanted / 2).clamp(32, 256);
        if !self.primed {
            if wrote.wrapping_sub(self.read) < wanted + margin {
                into.fill(0.0);
                return false;
            }
            // From the newest, less what is wanted and what is in hand.
            self.read = wrote.wrapping_sub(wanted + margin);
            self.primed = true;
        }
        let mut slipped = false;
        if wrote.wrapping_sub(self.read) > wanted + AHEAD {
            self.read = wrote.wrapping_sub(wanted + margin);
            slipped = true;
        }
        if wrote.wrapping_sub(self.read) < wanted {
            // Too little: silence, and a new start once there is enough.
            into.fill(0.0);
            self.primed = false;
            return true;
        }
        for sample in into.iter_mut() {
            *sample = f64::from(f32::from_bits(
                self.ring.held[self.read % RING].load(Ordering::Relaxed),
            ));
            self.read = self.read.wrapping_add(1);
        }
        slipped
    }
}

/// A round trip being timed: the probe that goes out and what comes in
/// from the sample its first went out.
struct Trial {
    of: u64,
    probe: Vec<f32>,
    heard: Vec<f32>,
    at: usize,
}

/// What goes in and comes out, kept: a frame is the two, of full scale.
struct Tape {
    frames: Vec<[f32; 2]>,
    most: usize,
}

/// Something handed to the callback and handed back: `fresh` is what
/// the callback has yet to take, `done` what it gave back.
struct Hatch<T> {
    fresh: Option<Box<T>>,
    done: Option<Box<T>>,
    /// Asks the callback to hand back what it has.
    back: bool,
}

impl<T> Hatch<T> {
    const fn new() -> Self {
        Self {
            fresh: None,
            done: None,
            back: false,
        }
    }
}

/// A circuit and the signal that goes round through it.
struct Playing {
    runtime: Runtime,
    input: Arc<Vec<f64>>,
    at: usize,
    /// The volts that are full scale going out.
    scale: f64,
    into: Vec<f64>,
    out: Vec<f64>,
    /// What came in, of full scale, as it was before it was made volts.
    raw: Vec<f64>,
}

impl Playing {
    fn new(model: Compiled, positions: &[f64], input: Arc<Vec<f64>>, scale: f64) -> Self {
        let mut runtime = Runtime::new(model);
        for (control, position) in positions.iter().enumerate() {
            runtime.set(control, *position);
        }
        runtime.settle();
        runtime.rest();
        Self {
            runtime,
            input,
            at: 0,
            scale,
            into: vec![0.0; MOST],
            out: vec![0.0; MOST],
            raw: vec![0.0; MOST],
        }
    }

    /// The next of the signal that goes round, as volts, where it goes
    /// in.
    fn round(&mut self, frames: usize) {
        for sample in &mut self.into[..frames] {
            *sample = self.input[self.at];
            self.at = if self.at + 1 == self.input.len() {
                0
            } else {
                self.at + 1
            };
        }
    }

    /// What is in `into` through the circuit: the next samples, as volts.
    fn play(&mut self, frames: usize) -> &mut [f64] {
        self.runtime
            .process(&self.into[..frames], &mut self.out[..frames]);
        &mut self.out[..frames]
    }

    /// The next samples of the signal that goes round, as volts.
    fn next(&mut self, frames: usize) -> &mut [f64] {
        self.round(frames);
        self.play(frames)
    }
}

/// A signal's round as it is worked out ahead, twice over: what is
/// heard is on one side, and a circuit put back to where it was makes
/// on the other (`daudio_live::round`). The thread that makes writes
/// it and the output's callback reads it, and neither waits for the
/// other.
struct Round {
    length: usize,
    sides: [Vec<AtomicU32>; 2],
    /// Where what one run made of each side ends, where that is known.
    ends: [AtomicUsize; 2],
    /// What the output is asked last, as [`asked`] packs it.
    asked: AtomicU64,
    /// What the output says: the side it is on, where in the round, and
    /// the last it was asked that it has taken.
    on: AtomicUsize,
    at: AtomicUsize,
    seen: AtomicU32,
}

/// How many bits of what is asked the place takes.
const PLACE: u32 = 29;

/// Something asked of the output in one number, for one store: its
/// number, whether the step is taken out, the side and the place.
fn asked(ask: Ask) -> u64 {
    let to = ask.to.unwrap_or(To {
        side: NONE,
        from: 0,
        soft: false,
    });
    (u64::from(ask.serial) << 32)
        | (u64::from(to.soft) << (PLACE + 2))
        | ((to.side as u64) << PLACE)
        | (to.from as u64 & ((1 << PLACE) - 1))
}

#[allow(clippy::cast_possible_truncation)]
fn ask(packed: u64) -> Ask {
    let side = ((packed >> PLACE) & 3) as usize;
    Ask {
        serial: (packed >> 32) as u32,
        to: (side != NONE).then_some(To {
            side,
            from: (packed & ((1 << PLACE) - 1)) as usize,
            soft: (packed >> (PLACE + 2)) & 1 == 1,
        }),
    }
}

impl Round {
    fn new(length: usize) -> Self {
        let side = || (0..length).map(|_| AtomicU32::new(0)).collect();
        Self {
            length,
            sides: [side(), side()],
            ends: [AtomicUsize::new(usize::MAX), AtomicUsize::new(usize::MAX)],
            asked: AtomicU64::new(0),
            on: AtomicUsize::new(NONE),
            at: AtomicUsize::new(0),
            seen: AtomicU32::new(0),
        }
    }
}

/// What is made, on its way to the sound output: one thread writes and
/// the output's callback reads, and neither waits for the other.
struct Line {
    held: Vec<AtomicU32>,
    wrote: AtomicUsize,
    read: AtomicUsize,
    /// How many samples are to wait in it.
    depth: AtomicUsize,
    /// The most samples the output asked for at once.
    asks: AtomicUsize,
    /// How many times the output found too little in it.
    gaps: AtomicU64,
    /// A round that is played in the line's place, and one more with
    /// each change of it.
    round: Mutex<Option<Arc<Round>>>,
    rounds: AtomicU64,
}

impl Line {
    fn new() -> Self {
        Self {
            held: (0..LINE).map(|_| AtomicU32::new(0)).collect(),
            wrote: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
            depth: AtomicUsize::new(2 * BLOCK),
            asks: AtomicUsize::new(0),
            gaps: AtomicU64::new(0),
            round: Mutex::new(None),
            rounds: AtomicU64::new(0),
        }
    }

    /// How many samples wait in it.
    fn waiting(&self) -> usize {
        self.wrote
            .load(Ordering::Acquire)
            .wrapping_sub(self.read.load(Ordering::Acquire))
    }

    fn push(&self, samples: &[f32]) {
        let mut at = self.wrote.load(Ordering::Relaxed);
        for sample in samples {
            self.held[at % LINE].store(sample.to_bits(), Ordering::Relaxed);
            at = at.wrapping_add(1);
        }
        self.wrote.store(at, Ordering::Release);
    }

    /// Plays a round in the line's place, or the line again.
    fn play_round(&self, round: Option<Arc<Round>>) {
        if let Ok(mut held) = self.round.lock() {
            *held = round;
        }
        self.rounds.fetch_add(1, Ordering::Release);
    }
}

/// The output's own: what takes from the line.
struct Taker {
    desk: Arc<Desk>,
    /// Whether the line was let fill before it was taken from.
    primed: bool,
    round: Option<Arc<Round>>,
    rounds: u64,
    /// What reads the round.
    heard: Heard,
}

impl Taker {
    fn new(desk: &Arc<Desk>) -> Self {
        Self {
            desk: Arc::clone(desk),
            primed: false,
            round: None,
            rounds: 0,
            heard: Heard::new(1),
        }
    }

    /// Fills one block of the output's: `channels` samples a frame, the
    /// same in each. Where there is too little to take, silence.
    fn take(&mut self, out: &mut [f32], channels: usize) {
        let desk = Arc::clone(&self.desk);
        let line = &desk.line;
        let channels = channels.max(1);
        let frames = out.len() / channels;
        line.asks.fetch_max(frames, Ordering::Relaxed);
        let rounds = line.rounds.load(Ordering::Acquire);
        if rounds != self.rounds
            && let Ok(held) = line.round.try_lock()
        {
            // What it had is kept alive by the thread that makes: nothing
            // is freed here.
            self.round.clone_from(&held);
            self.rounds = rounds;
            self.heard = Heard::new(self.round.as_ref().map_or(1, |round| round.length));
            self.primed = false;
        }
        if !desk.playing.load(Ordering::Relaxed) || desk.cannot.load(Ordering::Relaxed) {
            // Nothing plays: what waits in the line is not played later.
            out.fill(0.0);
            line.read
                .store(line.wrote.load(Ordering::Acquire), Ordering::Release);
            self.primed = false;
            return;
        }
        if let Some(round) = self.round.as_deref() {
            let last = ask(round.asked.load(Ordering::Acquire));
            if last.serial != self.heard.seen() {
                self.heard.ask(last);
            }
            for (side, end) in round.ends.iter().enumerate() {
                self.heard.ends(side, end.load(Ordering::Acquire));
            }
            let mut some = [0.0_f32; 256];
            for frames in out.chunks_mut(some.len() * channels) {
                let count = frames.len() / channels;
                self.heard.pull(&mut some[..count], |side, at| {
                    f32::from_bits(round.sides[side][at].load(Ordering::Relaxed))
                });
                // What was made went through the limiter as it was
                // made; a step that is being taken out is added to it
                // here, and nothing goes out over the limiter's ceiling.
                #[allow(clippy::cast_possible_truncation)]
                let ceiling = CEILING as f32;
                for (frame, sample) in frames.chunks_mut(channels).zip(&some) {
                    frame.fill(if desk.silent {
                        0.0
                    } else {
                        sample.clamp(-ceiling, ceiling)
                    });
                }
            }
            round.on.store(self.heard.side(), Ordering::Release);
            round.at.store(self.heard.at(), Ordering::Release);
            round.seen.store(self.heard.seen(), Ordering::Release);
            return;
        }
        let read = line.read.load(Ordering::Relaxed);
        let waiting = line.wrote.load(Ordering::Acquire).wrapping_sub(read);
        if !self.primed {
            if waiting < line.depth.load(Ordering::Relaxed).max(frames) {
                out.fill(0.0);
                return;
            }
            self.primed = true;
        }
        let there = waiting.min(frames);
        for (n, frame) in out.chunks_mut(channels).enumerate() {
            let sample = if n < there {
                f32::from_bits(line.held[read.wrapping_add(n) % LINE].load(Ordering::Relaxed))
            } else {
                0.0
            };
            frame.fill(if desk.silent { 0.0 } else { sample });
        }
        line.read.store(read.wrapping_add(there), Ordering::Release);
        if there < frames {
            // It ran dry: a gap, and it is let fill again.
            line.gaps.fetch_add(1, Ordering::Relaxed);
            self.primed = false;
        }
    }
}

/// What the callback and the rest of the process share.
struct Desk {
    /// What is made, on its way to the output.
    line: Line,
    /// One more with each signal loaded, and what a block of it took
    /// before sound started, in microseconds.
    loads: AtomicU64,
    before: AtomicU64,
    least: AtomicU64,
    /// A sound input goes through a circuit that does not keep up, and
    /// nothing is played.
    cannot: AtomicBool,
    /// How many samples the round is that is worked out ahead, or none;
    /// how many samples it is until what is heard is the knobs as they
    /// are, or none; how many after a knob is turned it is heard; and
    /// whether anything of it is heard yet.
    round: AtomicU64,
    togo: AtomicU64,
    later: AtomicU64,
    sounding: AtomicBool,
    /// What a second of its blocks took of what it lasts, the least and
    /// the most of the last few, and how many seconds until blocks
    /// nobody hears are timed again: numbers as bits, none where not
    /// known or not so.
    swing: [AtomicU64; 2],
    again: AtomicU64,
    /// What a block took of late, in nanoseconds, for when none is made.
    lately: AtomicU64,
    /// A circuit to play next, and whether the callback has yet to take
    /// it. What the callback stops playing is left here to be freed.
    door: Mutex<(bool, Option<Box<Playing>>)>,
    positions: [AtomicU64; KNOBS],
    /// One more with each knob turned.
    turned: AtomicU64,
    playing: AtomicBool,
    /// Writes silence: the circuit is played and timed, and not heard.
    silent: bool,
    nanos: AtomicU64,
    blocks: AtomicU64,
    worst: AtomicU64,
    overruns: AtomicU64,
    clipped: AtomicU64,
    frames: AtomicU64,
    /// How many times a sample the model steps, and what the solver of
    /// its devices' equations did: the steps of the model, the solver's
    /// in all, the most for one, and those it had no answer for.
    over: AtomicU64,
    solved: [AtomicU64; 4],
    /// How many samples later a sound comes out of the model.
    delay: AtomicU64,
    /// Whether a sound input goes in, in the signal's place, and the
    /// volts a full-scale sample of what goes in stands for.
    listen: AtomicBool,
    full_scale: AtomicU64,
    /// The meters: the largest that came in and went out since they
    /// were read, of full scale, as the bits of a number that is not
    /// negative; samples that came in at full scale; blocks for which
    /// the input was out of step.
    in_peak: AtomicU64,
    out_peak: AtomicU64,
    in_clipped: AtomicU64,
    slips: AtomicU64,
    /// A round trip to time, and a tape to keep what is played on.
    trial: Mutex<Hatch<Trial>>,
    tape: Mutex<Hatch<Tape>>,
    /// How many frames are on the tape, while there is one.
    taped: AtomicU64,
    recording: AtomicBool,
}

impl Desk {
    fn new(silent: bool) -> Self {
        Self {
            line: Line::new(),
            loads: AtomicU64::new(0),
            before: AtomicU64::new(f64::NAN.to_bits()),
            least: AtomicU64::new(f64::NAN.to_bits()),
            cannot: AtomicBool::new(false),
            round: AtomicU64::new(0),
            togo: AtomicU64::new(0),
            later: AtomicU64::new(0),
            sounding: AtomicBool::new(false),
            swing: [
                AtomicU64::new(f64::NAN.to_bits()),
                AtomicU64::new(f64::NAN.to_bits()),
            ],
            again: AtomicU64::new(f64::NAN.to_bits()),
            lately: AtomicU64::new(0),
            door: Mutex::new((false, None)),
            positions: std::array::from_fn(|_| AtomicU64::new(0)),
            turned: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            silent,
            nanos: AtomicU64::new(0),
            blocks: AtomicU64::new(0),
            worst: AtomicU64::new(0),
            overruns: AtomicU64::new(0),
            clipped: AtomicU64::new(0),
            over: AtomicU64::new(0),
            solved: [const { AtomicU64::new(0) }; 4],
            frames: AtomicU64::new(BLOCK as u64),
            delay: AtomicU64::new(0),
            listen: AtomicBool::new(false),
            full_scale: AtomicU64::new(1.0_f64.to_bits()),
            in_peak: AtomicU64::new(0),
            out_peak: AtomicU64::new(0),
            in_clipped: AtomicU64::new(0),
            slips: AtomicU64::new(0),
            trial: Mutex::new(Hatch::new()),
            tape: Mutex::new(Hatch::new()),
            taped: AtomicU64::new(0),
            recording: AtomicBool::new(false),
        }
    }
}

/// The stand-in for a cable from the output back to the input.
struct Cable {
    line: Vec<f32>,
    at: usize,
    frame: u64,
}

/// The callback's own.
struct Voice {
    desk: Arc<Desk>,
    current: Option<Box<Playing>>,
    /// One more with each circuit taken through the door.
    taken: u64,
    seen: u64,
    rate: f64,
    ends: Ends,
    reader: Reader,
    trial: Option<Box<Trial>>,
    tape: Option<Box<Tape>>,
    /// Where nothing is played into: what stands for a cable.
    cable: Option<Cable>,
    /// What of the probe went out in each frame of a block.
    sent: Vec<f32>,
}

impl Voice {
    fn new(desk: &Arc<Desk>, rate: f64, ring: &Arc<Ring>, cable: bool) -> Self {
        Self {
            desk: Arc::clone(desk),
            current: None,
            taken: 0,
            seen: 0,
            rate,
            ends: Ends::new(rate),
            reader: Reader {
                ring: Arc::clone(ring),
                read: 0,
                primed: false,
            },
            trial: None,
            tape: None,
            cable: cable.then(|| Cable {
                line: vec![0.0; CABLE],
                at: 0,
                frame: 0,
            }),
            sent: vec![0.0; MOST],
        }
    }

    /// What was handed in is taken, and what is finished handed back,
    /// where the hatch is free this instant.
    fn hatches(&mut self) {
        if let Ok(mut hatch) = self.desk.trial.try_lock() {
            if self.trial.is_none() {
                self.trial = hatch.fresh.take();
            }
            if self
                .trial
                .as_ref()
                .is_some_and(|trial| trial.at >= trial.heard.len())
                && hatch.done.is_none()
            {
                hatch.done = self.trial.take();
            }
        }
        if let Ok(mut hatch) = self.desk.tape.try_lock() {
            if self.tape.is_none() {
                self.tape = hatch.fresh.take();
            }
            if hatch.back && self.tape.is_some() && hatch.done.is_none() {
                hatch.done = self.tape.take();
                hatch.back = false;
            }
        }
    }

    /// What stands for a cable hears what the probe sent, a while ago.
    fn cable(&mut self, probe: f32) {
        let Some(cable) = self.cable.as_mut() else {
            return;
        };
        let back = cable.line[cable.at];
        cable.line[cable.at] = probe;
        cable.at = (cable.at + 1) % CABLE;
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let hum = (HUM.1
            * (2.0 * std::f64::consts::PI * HUM.0 * cable.frame as f64 / self.rate).sin())
            as f32;
        cable.frame += 1;
        self.reader.ring.push(0.5 * back + hum);
    }

    /// Takes what is behind the door, where it is open this instant.
    fn takes(&mut self) {
        let desk = Arc::clone(&self.desk);
        if let Ok(mut door) = desk.door.try_lock()
            && door.0
        {
            std::mem::swap(&mut self.current, &mut door.1);
            door.0 = false;
            self.taken += 1;
        }
        self.hatches();
    }

    /// Where in the signal that goes round the next sample is, and how
    /// long the signal is.
    fn place(&self) -> Option<(usize, usize)> {
        self.current
            .as_ref()
            .map(|current| (current.at, current.input.len()))
    }

    /// Makes one block: `channels` samples a frame, the same in each.
    /// Says whether the circuit made it: silence where nothing plays.
    fn fill(&mut self, out: &mut [f32], channels: usize) -> bool {
        let began = Instant::now();
        let desk = Arc::clone(&self.desk);
        self.takes();
        let channels = channels.max(1);
        let frames = out.len() / channels;
        let playing = desk.playing.load(Ordering::Relaxed);
        // What is not asked to play stays where it is, silent.
        let Some(mut current) = (if playing { self.current.take() } else { None }) else {
            out.fill(0.0);
            for _ in 0..frames {
                self.cable(0.0);
            }
            return false;
        };
        let turned = desk.turned.load(Ordering::Acquire);
        if turned != self.seen {
            self.seen = turned;
            for control in 0..current.runtime.controls().min(KNOBS) {
                let position = f64::from_bits(desk.positions[control].load(Ordering::Relaxed));
                current.runtime.set(control, position);
            }
        }
        let listen = desk.listen.load(Ordering::Relaxed);
        let full_scale = f64::from_bits(desk.full_scale.load(Ordering::Relaxed));
        let scale = current.scale;
        let recording = desk.recording.load(Ordering::Relaxed);
        let mut done = 0;
        while done < frames {
            let now = (frames - done).min(MOST);
            // What goes in: the sound input, or the signal gone round.
            if listen {
                if self.reader.pull(&mut current.raw[..now]) {
                    desk.slips.fetch_add(1, Ordering::Relaxed);
                }
                current.into[..now].copy_from_slice(&current.raw[..now]);
                self.ends.take(&mut current.into[..now], full_scale);
            } else {
                current.round(now);
                for (raw, volt) in current.raw[..now].iter_mut().zip(&current.into[..now]) {
                    *raw = volt / full_scale;
                }
            }
            let Playing {
                raw,
                out: made,
                runtime,
                into,
                ..
            } = &mut *current;
            runtime.process(&into[..now], &mut made[..now]);
            // While a round trip is timed the probe goes out in the
            // circuit's place, and what comes in is kept for it.
            self.sent[..now].fill(0.0);
            if let Some(trial) = self.trial.as_mut() {
                for n in 0..now {
                    if trial.at < trial.heard.len() {
                        let probe = trial.probe.get(trial.at).copied().unwrap_or(0.0);
                        #[allow(clippy::cast_possible_truncation)]
                        {
                            trial.heard[trial.at] = raw[n] as f32;
                        }
                        made[n] = f64::from(probe) * scale;
                        self.sent[n] = probe;
                        trial.at += 1;
                    }
                }
            }
            self.ends.give(&mut made[..now], scale);
            if recording && let Some(tape) = self.tape.as_mut() {
                for n in 0..now {
                    if tape.frames.len() < tape.most {
                        #[allow(clippy::cast_possible_truncation)]
                        tape.frames.push([raw[n] as f32, made[n] as f32]);
                    }
                }
                desk.taped
                    .store(tape.frames.len() as u64, Ordering::Relaxed);
            }
            for (frame, sample) in out[done * channels..(done + now) * channels]
                .chunks_mut(channels)
                .zip(&made[..now])
            {
                #[allow(clippy::cast_possible_truncation)]
                frame.fill(*sample as f32);
            }
            if self.cable.is_some() {
                // The probe alone goes down the stand-in for a cable:
                // what the circuit plays does not come back in.
                for n in 0..now {
                    let sent = self.sent[n];
                    self.cable(sent);
                }
            }
            done += now;
        }
        let seen = self.ends.read();
        desk.in_peak
            .fetch_max(seen.in_peak.to_bits(), Ordering::Relaxed);
        desk.out_peak
            .fetch_max(seen.out_peak.to_bits(), Ordering::Relaxed);
        desk.in_clipped
            .fetch_add(seen.in_clipped, Ordering::Relaxed);
        let took = u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX);
        desk.nanos.fetch_add(took, Ordering::Relaxed);
        desk.blocks.fetch_add(1, Ordering::Relaxed);
        desk.worst.fetch_max(took, Ordering::Relaxed);
        desk.clipped.fetch_add(seen.limited, Ordering::Relaxed);
        desk.frames.store(frames as u64, Ordering::Relaxed);
        let solved = current.runtime.solved();
        desk.over
            .store(current.runtime.model().over as u64, Ordering::Relaxed);
        desk.delay
            .store(current.runtime.delay() as u64, Ordering::Relaxed);
        desk.solved[0].fetch_add(solved.steps, Ordering::Relaxed);
        desk.solved[1].fetch_add(solved.iterations, Ordering::Relaxed);
        desk.solved[2].fetch_max(u64::from(solved.worst), Ordering::Relaxed);
        desk.solved[3].fetch_add(solved.held, Ordering::Relaxed);
        #[allow(clippy::cast_precision_loss)]
        if took as f64 > frames as f64 / self.rate * 1e9 {
            desk.overruns.fetch_add(1, Ordering::Relaxed);
        }
        self.current = Some(current);
        true
    }
}

fn say(line: &serde_json::Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// How long a block of 128 samples takes, in microseconds: blocks of the
/// signal through the circuit, one after another for thirty
/// milliseconds, on a copy that is then thrown away. The mean, and the
/// least of them: on a computer that is busy with something else the
/// mean is of that too, and the least is nearest to the circuit's own.
fn before(model: &Compiled, positions: &[f64], input: &Arc<Vec<f64>>) -> (f64, f64) {
    let mut trial = Playing::new(model.clone(), positions, Arc::clone(input), 1.0);
    let began = Instant::now();
    let mut blocks = 0_u32;
    let mut least = f64::INFINITY;
    while began.elapsed() < Duration::from_millis(30) {
        for _ in 0..16 {
            let from = Instant::now();
            trial.next(BLOCK);
            least = least.min(from.elapsed().as_secs_f64() * 1e6);
            blocks += 1;
        }
    }
    (
        began.elapsed().as_secs_f64() * 1e6 / f64::from(blocks.max(1)),
        least,
    )
}

/// What keeps the sound going: a device's stream, or a thread that
/// keeps time for none.
enum Going {
    #[cfg(feature = "device")]
    Device(#[allow(dead_code)] cpal::Stream),
    Nothing,
}

/// A round that is being worked out: what is to be made of it next,
/// and the knobs and the circuit that were last told to that.
struct Making {
    round: Arc<Round>,
    plan: Plan,
    turned: u64,
    taken: u64,
    /// A copy of the model for blocks nobody hears, and where in the
    /// signal it is; and until when none are made ([`Making::tries`]).
    trial: Option<(Runtime, usize)>,
    rests: Option<Instant>,
    /// How many blocks nobody hears are yet to be made and not counted,
    /// after a while in which none was (`daudio_live::ahead::AGAIN`).
    cold: u32,
}

impl Making {
    /// A round that is whole is played without the model: nothing is
    /// made, so nothing says what a block takes now, and a model that
    /// was slow only while it settled, or while the computer did
    /// something else, would be played round for ever with its knobs
    /// late. So a block is made that nobody hears, of a copy of the
    /// model, and how long it took is said, for the pace: three seconds
    /// of them that leave time spare, and the model is played in time
    /// again. Nothing where none is made now: the round is not whole,
    /// or a second of them left no time spare a while ago
    /// ([`Making::rest`]).
    fn tries(&mut self, voice: &Voice) -> Option<Duration> {
        let current = voice.current.as_ref()?;
        if !self.plan.whole() || voice.taken != self.taken {
            self.trial = None;
            return None;
        }
        if self.rests.is_some_and(|until| Instant::now() < until) {
            return None;
        }
        self.rests = None;
        let (runtime, at) = self
            .trial
            .get_or_insert_with(|| (current.runtime.clone(), current.at));
        let mut into = [0.0; BLOCK];
        for sample in &mut into {
            *sample = current.input[*at % current.input.len()];
            *at = (*at + 1) % current.input.len();
        }
        let mut out = [0.0; BLOCK];
        let began = Instant::now();
        runtime.process(&into, &mut out);
        Some(began.elapsed())
    }

    /// How many seconds until blocks nobody hears are timed again, where
    /// the round is whole and they are not timed now; no number
    /// otherwise.
    fn again(&self) -> f64 {
        match self.rests {
            Some(until) if self.plan.whole() => {
                let left = until
                    .saturating_duration_since(Instant::now())
                    .as_secs_f64();
                if left > 0.0 { left } else { f64::NAN }
            }
            _ => f64::NAN,
        }
    }

    /// A second of blocks nobody heard left no time spare: none are
    /// made for a while, and the first `cold` after it are not counted.
    fn rest(&mut self, cold: u32) {
        self.cold = cold;
        self.trial = None;
        self.rests = Some(Instant::now() + Duration::from_secs_f64(daudio_live::ahead::AGAIN));
    }

    /// Does what is next for the round (`daudio_live::round`), with the
    /// pace as it is given, and makes a block of it where that is next.
    /// Says how long the block took, or nothing where none was made.
    fn step(
        &mut self,
        voice: &mut Voice,
        share: f64,
        slack: usize,
        late: usize,
    ) -> Option<Duration> {
        let desk = Arc::clone(&voice.desk);
        let (round, length) = (Arc::clone(&self.round), self.round.length);
        // What the output says, and what changed here: a knob turned,
        // another circuit.
        let seen = round.seen.load(Ordering::Acquire);
        self.plan.heard(
            round.on.load(Ordering::Acquire),
            round.at.load(Ordering::Acquire),
            seen,
        );
        let turned = desk.turned.load(Ordering::Acquire);
        if turned != self.turned {
            self.turned = turned;
            self.plan.turned();
            // The copy that is timed is of the knobs as they were.
            self.trial = None;
        }
        if voice.taken != self.taken {
            self.taken = voice.taken;
            self.plan.another();
        }
        let current = voice.current.as_mut()?;
        let step = self.plan.next(share, slack, late, &mut current.runtime);
        if let Some((from, to)) = step.copy {
            for (from, to) in round.sides[from].iter().zip(&round.sides[to]) {
                to.store(from.load(Ordering::Relaxed), Ordering::Relaxed);
            }
            round.ends[to].store(usize::MAX, Ordering::Release);
        }
        if let Some(ask) = step.ask {
            round.asked.store(asked(ask), Ordering::Release);
        }
        if let Some(place) = step.moved {
            current.at = place;
        }
        if let Some(level) = step.level {
            // The limiter as it was there: what goes out goes through
            // it as it is made.
            voice.ends.follow(level);
        }
        if step.knobs {
            for control in 0..current.runtime.controls().min(KNOBS) {
                let position = f64::from_bits(desk.positions[control].load(Ordering::Relaxed));
                current.runtime.set(control, position);
            }
        }
        let says = self.plan.says(share, slack, late);
        desk.togo.store(
            says.togo.map_or(0, |togo| togo.max(1) as u64),
            Ordering::Relaxed,
        );
        desk.later.store(says.delay as u64, Ordering::Relaxed);
        desk.sounding.store(says.sounding, Ordering::Relaxed);
        let (side, place) = step.make?;
        current.at = place;
        let mut block = [0.0_f32; BLOCK];
        let began = Instant::now();
        if !voice.fill(&mut block, 1) {
            // Stopped meanwhile: the circuit is where it was.
            return None;
        }
        let took = began.elapsed();
        // Another circuit came through the door as the block was made:
        // the block is of that, and of no place in this.
        let current = voice
            .current
            .as_ref()
            .filter(|_| voice.taken == self.taken)?;
        for (n, sample) in block.iter().enumerate() {
            round.sides[side][(place + n) % length].store(sample.to_bits(), Ordering::Relaxed);
        }
        let end = self
            .plan
            .made(BLOCK, &current.runtime, voice.ends.envelope());
        round.ends[side].store(end, Ordering::Release);
        Some(took)
    }
}

/// Starts the thread that makes the sound: blocks of the circuit into
/// the line for as long as less waits there than should, or the
/// signal's round ahead of what is heard of it where the circuit is
/// slower than the sound.
fn make(mut voice: Voice) {
    std::thread::spawn(move || {
        let desk = Arc::clone(&voice.desk);
        let line = &desk.line;
        let rate = voice.rate;
        #[allow(clippy::cast_precision_loss)]
        let lasts = BLOCK as f64 / rate;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let samples = |seconds: f64| (seconds * rate).ceil() as usize;
        let mut pace = Pace::new(lasts, None);
        // What a block took before sound, on average, of what it lasts.
        let mut before = 0.0;
        let mut block = [0.0_f32; BLOCK];
        let mut making: Option<Making> = None;
        // Rounds that are played no longer, until the output has let go
        // of them: they are freed here and not in its callback.
        let mut retired: Vec<Arc<Round>> = Vec::new();
        let mut loaded = 0;
        let mut gaps = 0;
        loop {
            if !desk.playing.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            retired.retain(|round| Arc::strong_count(round) > 1);
            // A signal loaded: what its blocks take is measured anew.
            let loads = desk.loads.load(Ordering::Acquire);
            if loads != loaded {
                loaded = loads;
                // By the least a block took before sound: the mean is
                // of whatever else this computer was doing as well.
                let least = 1e-6 * f64::from_bits(desk.least.load(Ordering::Relaxed));
                pace = Pace::new(lasts, Some(least));
                before = 1e-6 * f64::from_bits(desk.before.load(Ordering::Relaxed)) / lasts;
                if let Some(old) = making.take() {
                    retired.push(old.round);
                    line.play_round(None);
                }
                desk.round.store(0, Ordering::Relaxed);
                desk.cannot.store(false, Ordering::Relaxed);
            }
            voice.takes();
            let Some((at, length)) = voice.place() else {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            };
            let listening = desk.listen.load(Ordering::Relaxed);
            let dry = line.gaps.load(Ordering::Relaxed);
            // Slower than the sound: its blocks take longer than they
            // last, said steadily and not by one second of them, or the
            // line runs dry as long as it can be made.
            let slow = pace.slow() || (dry != gaps && pace.deepest());
            if dry != gaps {
                gaps = dry;
                pace.dry();
            }
            if listening {
                // Nothing of a sound input can be worked out ahead. It
                // is played again once the blocks steadily leave time
                // spare.
                if let Some(old) = making.take() {
                    retired.push(old.round);
                    line.play_round(None);
                    desk.round.store(0, Ordering::Relaxed);
                }
                if slow {
                    desk.cannot.store(true, Ordering::Relaxed);
                } else if pace.keeps() {
                    desk.cannot.store(false, Ordering::Relaxed);
                }
            } else if making.is_some() && pace.keeps() {
                // Its blocks steadily leave time spare after all: the
                // line again, and a knob is heard at once.
                let old = making.take().expect("a round is being made");
                retired.push(old.round);
                line.play_round(None);
                desk.round.store(0, Ordering::Relaxed);
            } else if slow && making.is_none() {
                let round = Arc::new(Round::new(length));
                line.play_round(Some(Arc::clone(&round)));
                desk.round.store(length as u64, Ordering::Relaxed);
                desk.sounding.store(false, Ordering::Relaxed);
                let weighs = voice
                    .current
                    .as_ref()
                    .map_or(1, |current| current.runtime.weighs());
                making = Some(Making {
                    round,
                    plan: Plan::new(length, at, weighs),
                    turned: voice.seen,
                    taken: voice.taken,
                    trial: None,
                    cold: 0,
                    rests: None,
                });
            }
            // Until a second of blocks is measured nothing is known of
            // how their time varies: four blocks wait.
            let unknown = if pace.measured() { 0 } else { 4 * BLOCK };
            let wanted = samples(pace.depth())
                .max(line.asks.load(Ordering::Relaxed) + BLOCK)
                .max(unknown);
            line.depth.store(wanted.min(LINE / 2), Ordering::Relaxed);

            let Some(now) = making.as_mut() else {
                if !desk.cannot.load(Ordering::Relaxed) && line.waiting() >= wanted {
                    std::thread::sleep(Duration::from_micros(300));
                    continue;
                }
                let began = Instant::now();
                voice.fill(&mut block, 1);
                pace.took(began.elapsed().as_secs_f64());
                line.push(&block);
                continue;
            };
            if now.round.length != length {
                // Another signal behind the door: a round of its length.
                let old = making.take().expect("a round is being made");
                retired.push(old.round);
                line.play_round(None);
                desk.round.store(0, Ordering::Relaxed);
                continue;
            }
            // The pace the round is planned with: by the mean of the
            // blocks before sound until blocks are measured, since the
            // pace has their least until then; how far a stretch of
            // blocks may fall behind it; and how far the output may be
            // past where it said it is, which is a block of this
            // thread's and one of its own.
            let share = if pace.measured() {
                pace.share()
            } else {
                pace.share().max(before)
            };
            let slack = samples(pace.behind());
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let late = BLOCK * (2 + share.clamp(0.0, 64.0).ceil() as usize)
                + line.asks.load(Ordering::Relaxed);
            let (least, most) = pace.swing().unwrap_or((f64::NAN, f64::NAN));
            desk.swing[0].store(least.to_bits(), Ordering::Relaxed);
            desk.swing[1].store(most.to_bits(), Ordering::Relaxed);
            desk.again.store(now.again().to_bits(), Ordering::Relaxed);
            match now.step(&mut voice, share, slack, late) {
                Some(took) => {
                    pace.took(took.as_secs_f64());
                }
                None => match now.tries(&voice) {
                    Some(_) if now.cold > 0 => now.cold -= 1,
                    Some(took) => {
                        if pace.took(took.as_secs_f64()) && !pace.spare() {
                            now.rest(pace.window());
                        }
                    }
                    None => std::thread::sleep(Duration::from_millis(1)),
                },
            }
        }
    });
}

/// Takes from the line into nothing: a thread that asks for a block each
/// time one would be due.
fn into_nothing(voice: Voice) -> Going {
    let mut taker = Taker::new(&voice.desk);
    #[allow(clippy::cast_precision_loss)]
    let lasts = Duration::from_secs_f64(BLOCK as f64 / voice.rate);
    make(voice);
    std::thread::spawn(move || {
        let mut block = [0.0_f32; BLOCK * 2];
        let mut due = Instant::now();
        loop {
            taker.take(&mut block, 2);
            due += lasts;
            match due.checked_duration_since(Instant::now()) {
                Some(wait) => std::thread::sleep(wait),
                // Behind by more than it can catch up: from now.
                None => due = Instant::now(),
            }
        }
    });
    Going::Nothing
}

#[cfg(feature = "device")]
fn into_device(desk: &Arc<Desk>, ring: &Arc<Ring>) -> Result<(Going, f64, String), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("this computer has no sound output")?;
    let usual = device
        .default_output_config()
        .map_err(|error| format!("the sound output says nothing of itself: {error}"))?;
    // The output's own rate where live play takes it, which is any
    // rate whose half is above what a model is judged to; else the
    // nearest the output gives that it takes. There was a list of four
    // here, and an output at any other rate was asked for 48 kHz or
    // refused.
    let floating: Vec<cpal::SupportedStreamConfigRange> = device
        .supported_output_configs()
        .map_err(|error| format!("the sound output says nothing of itself: {error}"))?
        .filter(|range| range.sample_format() == cpal::SampleFormat::F32)
        .collect();
    let gives: Vec<(u32, u32)> = floating
        .iter()
        .map(|range| (range.min_sample_rate(), range.max_sample_rate()))
        .collect();
    let at = daudio_core::live::rate_of_output(usual.sample_rate(), &gives)?;
    let chosen = if at == usual.sample_rate() && usual.sample_format() == cpal::SampleFormat::F32 {
        usual
    } else {
        floating
            .into_iter()
            .find_map(|range| range.try_with_sample_rate(at))
            .ok_or("the sound output takes no floating point at a rate live play takes")?
    };
    let rate = f64::from(chosen.sample_rate());
    let channels = usize::from(chosen.channels());
    // Short blocks, where the output takes them: what is played is
    // heard that much sooner after a knob is turned.
    let short = match chosen.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max }
            if (*min..=*max).contains(&(BLOCK as u32)) =>
        {
            cpal::BufferSize::Fixed(BLOCK as u32)
        }
        _ => cpal::BufferSize::Default,
    };
    let mut config: cpal::StreamConfig = chosen.into();
    config.buffer_size = short;
    make(Voice::new(desk, rate, ring, false));
    let mut taker = Taker::new(desk);
    let late = Arc::clone(desk);
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| taker.take(data, channels),
            move |error: cpal::Error| {
                // The output says it ran dry: a gap.
                if matches!(error.kind(), cpal::ErrorKind::Xrun) {
                    late.line.gaps.fetch_add(1, Ordering::Relaxed);
                }
            },
            None,
        )
        .map_err(|error| format!("the sound output did not start: {error}"))?;
    stream
        .play()
        .map_err(|error| format!("the sound output did not start: {error}"))?;
    let name = if desk.silent {
        "this computer's sound output, silenced"
    } else {
        "this computer's sound output"
    };
    Ok((Going::Device(stream), rate, name.to_owned()))
}

#[cfg(not(feature = "device"))]
fn into_device(_: &Arc<Desk>, _: &Arc<Ring>) -> Result<(Going, f64, String), String> {
    Err("this daudio was built without a way to the sound output".to_owned())
}

/// Opens a sound input, whose callback writes one channel of what
/// comes into the ring: the one named by a part of its name, or the
/// computer's usual one. It must give the output's rate: nothing here
/// changes a rate while it plays.
#[cfg(feature = "device")]
fn listen_to(
    ring: &Arc<Ring>,
    rate: f64,
    channel: usize,
    named: Option<&str>,
) -> Result<(cpal::Stream, String), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let name_of = |device: &cpal::Device| {
        device.description().map_or_else(
            |_| "a sound input".to_owned(),
            |said| said.name().to_owned(),
        )
    };
    let device = match named {
        Some(part) => {
            let all: Vec<cpal::Device> = host
                .input_devices()
                .map_err(|error| format!("the sound inputs cannot be listed: {error}"))?
                .collect();
            let wanted = part.to_lowercase();
            let names: Vec<String> = all.iter().map(name_of).collect();
            all.into_iter()
                .zip(&names)
                .find(|(_, name)| name.to_lowercase().contains(&wanted))
                .map(|(device, _)| device)
                .ok_or_else(|| {
                    format!(
                        "no sound input is called anything like `{part}`: there are {}",
                        if names.is_empty() {
                            "none".to_owned()
                        } else {
                            names.join(", ")
                        }
                    )
                })?
        }
        None => host
            .default_input_device()
            .ok_or("this computer has no sound input")?,
    };
    let name = name_of(&device);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let wanted = rate.round() as u32;
    let chosen = device
        .supported_input_configs()
        .map_err(|error| format!("{name} says nothing of itself: {error}"))?
        .filter(|range| {
            matches!(
                range.sample_format(),
                cpal::SampleFormat::F32 | cpal::SampleFormat::I16
            ) && usize::from(range.channels()) >= channel
        })
        .find_map(|range| range.try_with_sample_rate(wanted))
        .ok_or_else(|| {
            format!(
                "{name} does not give channel {channel} at {wanted} samples a second, the sound \
                 output's rate: set the two to the same rate"
            )
        })?;
    let channels = usize::from(chosen.channels());
    let format = chosen.sample_format();
    let short = match chosen.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max }
            if (*min..=*max).contains(&(BLOCK as u32)) =>
        {
            cpal::BufferSize::Fixed(BLOCK as u32)
        }
        _ => cpal::BufferSize::Default,
    };
    let mut config: cpal::StreamConfig = chosen.into();
    config.buffer_size = short;
    let late = |_: cpal::Error| {};
    let which = channel - 1;
    let stream = match format {
        cpal::SampleFormat::F32 => {
            let ring = Arc::clone(ring);
            device.build_input_stream(
                config,
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    for frame in data.chunks(channels) {
                        ring.push(frame.get(which).copied().unwrap_or(0.0));
                    }
                },
                late,
                None,
            )
        }
        _ => {
            let ring = Arc::clone(ring);
            device.build_input_stream(
                config,
                move |data: &[i16], _: &cpal::InputCallbackInfo| {
                    for frame in data.chunks(channels) {
                        ring.push(f32::from(frame.get(which).copied().unwrap_or(0)) / 32_768.0);
                    }
                },
                late,
                None,
            )
        }
    }
    .map_err(|error| format!("{name} did not start: {error}"))?;
    stream
        .play()
        .map_err(|error| format!("{name} did not start: {error}"))?;
    Ok((stream, format!("{name}, channel {channel}")))
}

/// Times a round trip: hands the callback a probe, waits for what it
/// heard, and says where in it the probe lies.
fn time_trip(desk: &Arc<Desk>, rate: f64, of: u64) {
    #[allow(clippy::cast_possible_truncation)]
    let probe: Vec<f32> = delay::probe(rate)
        .iter()
        .map(|sample| PROBED * *sample as f32)
        .collect();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let listened = (LISTENED * rate) as usize + probe.len();
    let handed = {
        let Ok(mut hatch) = desk.trial.lock() else {
            return;
        };
        if hatch.fresh.is_some() {
            false
        } else {
            hatch.done = None;
            hatch.fresh = Some(Box::new(Trial {
                of,
                probe,
                heard: vec![0.0; listened],
                at: 0,
            }));
            true
        }
    };
    if !handed {
        say(&json!({ "trip": { "of": of, "said": "another round trip is being timed" } }));
        return;
    }
    let desk = Arc::clone(desk);
    std::thread::spawn(move || {
        let began = Instant::now();
        let heard = loop {
            std::thread::sleep(Duration::from_millis(20));
            if let Ok(mut hatch) = desk.trial.lock()
                && let Some(done) = hatch.done.take()
            {
                break Some(done);
            }
            if began.elapsed() > Duration::from_secs(4) {
                // Nothing played it: it is taken back.
                if let Ok(mut hatch) = desk.trial.lock() {
                    hatch.fresh = None;
                }
                break None;
            }
        };
        let Some(trial) = heard else {
            say(&json!({ "trip": {
                "of": of,
                "said": "the probe was not played: the engine is not playing",
            } }));
            return;
        };
        let sent: Vec<f64> = trial.probe.iter().map(|s| f64::from(*s)).collect();
        let came: Vec<f64> = trial.heard.iter().map(|s| f64::from(*s)).collect();
        say(&match delay::found(&sent, &came) {
            Some(found) if found.clear() => json!({ "trip": {
                "of": trial.of, "samples": found.samples, "stands": found.stands,
                "agrees": found.strength,
            } }),
            Some(found) => json!({ "trip": {
                "of": trial.of, "stands": found.stands, "agrees": found.strength,
            } }),
            None => json!({ "trip": {
                "of": trial.of,
                "said": "nothing at all came in at the sound input: it is silent",
            } }),
        });
    });
}

/// Writes a tape as it is read back: frames of two numbers of 32 bits,
/// what went in and what came out, of full scale.
fn write_tape(tape: &Tape, to: &str) -> Result<(), String> {
    let bytes: Vec<u8> = tape
        .frames
        .iter()
        .flat_map(|frame| {
            let [went, came] = *frame;
            went.to_le_bytes().into_iter().chain(came.to_le_bytes())
        })
        .collect();
    std::fs::write(to, bytes)
        .map_err(|error| format!("what was recorded cannot be written: {error}"))
}

/// Reads so many bytes that follow a line.
fn bytes(from: &mut impl Read, count: usize) -> Result<Vec<u8>, String> {
    if count > 64 << 20 {
        return Err("too much was sent at once".to_owned());
    }
    let mut held = vec![0; count];
    from.read_exact(&mut held)
        .map_err(|error| format!("what was sent stopped short: {error}"))?;
    Ok(held)
}

fn number<T: std::str::FromStr>(word: Option<&str>, what: &str) -> Result<T, String> {
    word.and_then(|word| word.parse().ok())
        .ok_or_else(|| format!("{what} is missing"))
}

/// `device`: `default`, the sound output; `silent`, the same with
/// silence written; `none`, nothing, in time.
pub fn run(device: &str) -> ExitCode {
    let desk = Arc::new(Desk::new(device == "silent"));
    let ring = Arc::new(Ring::new());
    let started = match device {
        "none" => Ok((
            into_nothing(Voice::new(&desk, 48_000.0, &ring, true)),
            48_000.0,
            "nothing: no sound is made".to_owned(),
        )),
        "default" | "silent" => into_device(&desk, &ring),
        other => Err(format!(
            "the device is {other}, and there are default, silent and none"
        )),
    };
    let (_going, rate, name) = match started {
        Ok(started) => started,
        Err(problem) => {
            say(&json!({ "failed": problem }));
            return ExitCode::FAILURE;
        }
    };
    say(&json!({ "ready": true, "rate": rate, "device": name }));

    {
        let desk = Arc::clone(&desk);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let blocks = desk.blocks.swap(0, Ordering::Relaxed);
                let nanos = desk.nanos.swap(0, Ordering::Relaxed);
                let worst = desk.worst.swap(0, Ordering::Relaxed);
                let steps = desk.solved[0].swap(0, Ordering::Relaxed);
                let taken = desk.solved[1].swap(0, Ordering::Relaxed);
                let most = desk.solved[2].swap(0, Ordering::Relaxed);
                let playing = desk.playing.load(Ordering::Relaxed);
                if !playing {
                    continue;
                }
                let before = f64::from_bits(desk.before.load(Ordering::Relaxed));
                // While nothing is made, what a block took is what the
                // last ones did.
                if let Some(each) = nanos.checked_div(blocks) {
                    desk.lately.store(each, Ordering::Relaxed);
                }
                let lately = desk.lately.load(Ordering::Relaxed);
                let round = desk.round.load(Ordering::Relaxed);
                let togo = desk.togo.load(Ordering::Relaxed);
                let cannot = desk.cannot.load(Ordering::Relaxed);
                #[allow(clippy::cast_precision_loss)]
                let seconds = |frames: u64| frames as f64 / rate;
                #[allow(clippy::cast_precision_loss)]
                say(&json!({
                    "state": if cannot {
                        "cannot keep up"
                    } else if round > 0 && togo > 0 {
                        "catching up"
                    } else {
                        "playing"
                    },
                    // What waits between the circuit and the output, in
                    // seconds; or the round that is worked out ahead,
                    // how long after a knob is turned it is heard, and
                    // how long until what is heard is the knobs as they
                    // are.
                    "ahead": if round > 0 || cannot {
                        json!(null)
                    } else {
                        json!(seconds(desk.line.depth.load(Ordering::Relaxed) as u64))
                    },
                    "round": if round > 0 {
                        // A number that is none is said as nothing.
                        let known = |bits: &AtomicU64| {
                            let number = f64::from_bits(bits.load(Ordering::Relaxed));
                            if number.is_finite() { json!(number) } else { json!(null) }
                        };
                        json!({
                            "length": seconds(round),
                            "takes": seconds(desk.later.load(Ordering::Relaxed)),
                            "togo": if togo > 0 { json!(seconds(togo)) } else { json!(null) },
                            "sounding": desk.sounding.load(Ordering::Relaxed),
                            "least": known(&desk.swing[0]),
                            "most": known(&desk.swing[1]),
                            "again": known(&desk.again),
                        })
                    } else {
                        json!(null)
                    },
                    "gaps": desk.line.gaps.load(Ordering::Relaxed),
                    "block": desk.frames.load(Ordering::Relaxed),
                    "mean": lately as f64 / 1e3,
                    "worst": worst as f64 / 1e3,
                    "overruns": desk.overruns.load(Ordering::Relaxed),
                    "clipped": desk.clipped.load(Ordering::Relaxed),
                    "over": desk.over.load(Ordering::Relaxed),
                    "solver": if steps == 0 { json!(null) } else { json!(taken as f64 / steps as f64) },
                    "most": most,
                    "held": desk.solved[3].load(Ordering::Relaxed),
                    "before": if before.is_finite() { json!(before) } else { json!(null) },
                    "delay": desk.delay.load(Ordering::Relaxed),
                    "listening": desk.listen.load(Ordering::Relaxed),
                    "in_peak": f64::from_bits(desk.in_peak.swap(0, Ordering::Relaxed)),
                    "out_peak": f64::from_bits(desk.out_peak.swap(0, Ordering::Relaxed)),
                    "in_clipped": desk.in_clipped.load(Ordering::Relaxed),
                    "slips": desk.slips.load(Ordering::Relaxed),
                    "recorded": if desk.recording.load(Ordering::Relaxed) {
                        json!(desk.taped.load(Ordering::Relaxed))
                    } else {
                        json!(null)
                    },
                }));
            }
        });
    }

    // The signal last loaded, for a circuit put in the place of another.
    let mut held: Option<(Arc<Vec<f64>>, f64)> = None;
    // The sound input, for as long as it is listened to.
    #[cfg(feature = "device")]
    let mut hearing: Option<cpal::Stream> = None;
    let standing_in = device == "none";
    let mut input = std::io::stdin().lock();
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) | Err(_) => return ExitCode::SUCCESS,
            Ok(_) => {}
        }
        let mut words = line.split_whitespace();
        let did = (|| -> Result<Option<serde_json::Value>, String> {
            match words.next() {
                Some(word @ ("load" | "swap")) => {
                    let mut into = 0.0_f64;
                    let (signal, scale, model) = if word == "load" {
                        let at: f64 = number(words.next(), "the rate")?;
                        if (at - rate).abs() > 0.5 {
                            return Err(format!(
                                "the circuit was compiled for {at} samples a second, and the \
                                 output runs at {rate}"
                            ));
                        }
                        let scale: f64 = number(words.next(), "the scale")?;
                        into = number(words.next(), "full scale going in")?;
                        let model: usize = number(words.next(), "the model's length")?;
                        let signal: usize = number(words.next(), "the signal's length")?;
                        let model = bytes(&mut input, model)?;
                        let signal: Vec<f64> = bytes(&mut input, signal)?
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|four| f64::from(f32::from_le_bytes(*four)))
                            .collect();
                        if signal.len() < 2
                            || scale.is_nan()
                            || scale <= 0.0
                            || into.is_nan()
                            || into <= 0.0
                        {
                            return Err("there is no signal to play".to_owned());
                        }
                        (Arc::new(signal), scale, model)
                    } else {
                        let model: usize = number(words.next(), "the model's length")?;
                        let model = bytes(&mut input, model)?;
                        let (signal, scale) =
                            held.clone().ok_or("no signal was loaded before it")?;
                        (signal, scale, model)
                    };
                    let positions: Vec<f64> = words.filter_map(|word| word.parse().ok()).collect();
                    let model = Compiled::from_bytes(&model).map_err(|problem| {
                        format!("the compiled circuit was not taken: {problem}")
                    })?;
                    if positions.len() != model.controls.len() || positions.len() > KNOBS {
                        return Err("the positions are not the circuit's controls'".to_owned());
                    }
                    if word == "load" {
                        let (mean, least) = before(&model, &positions, &signal);
                        desk.before.store(mean.to_bits(), Ordering::Relaxed);
                        desk.least.store(least.to_bits(), Ordering::Relaxed);
                    }
                    for (control, position) in positions.iter().enumerate() {
                        desk.positions[control].store(position.to_bits(), Ordering::Relaxed);
                    }
                    // Of a signal that goes round, full scale going in is
                    // its largest, as the backend says it.
                    if word == "load" && !desk.listen.load(Ordering::Relaxed) {
                        desk.full_scale.store(into.to_bits(), Ordering::Relaxed);
                    }
                    let next =
                        Box::new(Playing::new(model, &positions, Arc::clone(&signal), scale));
                    held = Some((signal, scale));
                    // What was played before, or was never taken, is
                    // freed here and not in the callback.
                    let old = {
                        let mut door = desk.door.lock().map_err(|_| "the engine broke")?;
                        door.0 = true;
                        door.1.replace(next)
                    };
                    drop(old);
                    if word == "load" {
                        desk.loads.fetch_add(1, Ordering::Release);
                    }
                    Ok(Some(json!({ "loaded": true })))
                }
                Some("set") => {
                    let control: usize = number(words.next(), "the control")?;
                    let position: f64 = number(words.next(), "the position")?;
                    // A knob set to where it stands was not turned:
                    // nothing is made again for it.
                    if control < KNOBS
                        && position.is_finite()
                        && desk.positions[control].swap(position.to_bits(), Ordering::Relaxed)
                            != position.to_bits()
                    {
                        desk.turned.fetch_add(1, Ordering::Release);
                    }
                    Ok(None)
                }
                Some("listen") => {
                    let full_scale: f64 = number(words.next(), "the input's full scale")?;
                    let channel: usize = number(words.next(), "the input's channel")?;
                    let named = words.collect::<Vec<_>>().join(" ");
                    if full_scale.is_nan() || full_scale <= 0.0 || channel == 0 {
                        return Err("the input's full scale or channel is not one".to_owned());
                    }
                    let name = if standing_in {
                        format!(
                            "a stand-in for a sound input: a {} Hz sine at {:.0} dBFS, and what \
                             a probe sends back after {CABLE} samples",
                            HUM.0,
                            20.0 * HUM.1.log10()
                        )
                    } else {
                        #[cfg(feature = "device")]
                        {
                            hearing = None;
                            let (stream, name) = listen_to(
                                &ring,
                                rate,
                                channel,
                                Some(named.as_str()).filter(|named| !named.is_empty()),
                            )?;
                            hearing = Some(stream);
                            name
                        }
                        #[cfg(not(feature = "device"))]
                        {
                            let _ = named;
                            return Err(
                                "this daudio was built without a way to a sound input".to_owned()
                            );
                        }
                    };
                    desk.full_scale
                        .store(full_scale.to_bits(), Ordering::Relaxed);
                    desk.listen.store(true, Ordering::Relaxed);
                    Ok(Some(json!({ "listening": true, "input": name })))
                }
                Some("latency") => {
                    let of: u64 = number(words.next(), "which asking it is")?;
                    if desk.listen.load(Ordering::Relaxed) {
                        time_trip(&desk, rate, of);
                    } else {
                        say(&json!({ "trip": {
                            "of": of,
                            "said": "no sound input is listened to: a round trip ends in one",
                        } }));
                    }
                    Ok(None)
                }
                Some("record") => {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let most = (RECORDED * rate) as usize;
                    let mut hatch = desk.tape.lock().map_err(|_| "the engine broke")?;
                    hatch.done = None;
                    hatch.back = false;
                    hatch.fresh = Some(Box::new(Tape {
                        frames: Vec::with_capacity(most),
                        most,
                    }));
                    desk.taped.store(0, Ordering::Relaxed);
                    desk.recording.store(true, Ordering::Relaxed);
                    Ok(Some(json!({ "recording": true })))
                }
                Some("keep") => {
                    let to = words.collect::<Vec<_>>().join(" ");
                    if to.is_empty() {
                        return Err("where to write what was recorded is missing".to_owned());
                    }
                    desk.recording.store(false, Ordering::Relaxed);
                    // The callback hands the tape back at its next block.
                    let began = Instant::now();
                    let tape = loop {
                        {
                            let mut hatch = desk.tape.lock().map_err(|_| "the engine broke")?;
                            if let Some(tape) = hatch.done.take().or_else(|| hatch.fresh.take()) {
                                break tape;
                            }
                            hatch.back = true;
                        }
                        if began.elapsed() > Duration::from_secs(2) {
                            return Err("nothing was being recorded".to_owned());
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    };
                    write_tape(&tape, &to)?;
                    Ok(Some(json!({ "kept": true, "frames": tape.frames.len() })))
                }
                Some("play") => {
                    desk.playing.store(true, Ordering::Relaxed);
                    Ok(None)
                }
                Some("stop") => {
                    desk.playing.store(false, Ordering::Relaxed);
                    Ok(None)
                }
                Some("quit") => Err(String::new()),
                Some(other) => Err(format!("{other} is not something the engine is told")),
                None => Ok(None),
            }
        })();
        match did {
            Ok(Some(said)) => say(&said),
            Ok(None) => {}
            Err(problem) if problem.is_empty() => return ExitCode::SUCCESS,
            Err(problem) => say(&json!({ "failed": problem })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use daudio_live::{Deck, Hints, Knob, Taper, Wanted, compile};

    fn divider() -> Compiled {
        let deck = Deck::read(
            "V_in in 0 DC 0 AC 1\nR1 in out 1e4\nR2 out 0 1e4\nC1 out 0 1e-9\n",
            &Hints {
                input: "V_in",
                ..Hints::default()
            },
        );
        compile(
            &deck,
            &Wanted {
                rate: 48_000.0,
                over: 1,
                output: "out".to_owned(),
                knobs: vec![],
            },
        )
        .unwrap()
    }

    fn voice(cable: bool) -> (Arc<Desk>, Voice) {
        let desk = Arc::new(Desk::new(false));
        let voice = Voice::new(&desk, 48_000.0, &Arc::new(Ring::new()), cable);
        (desk, voice)
    }

    /// The callback plays what is put behind the door, in every channel,
    /// against full scale, and hands back what it played before.
    #[test]
    fn the_callback_takes_a_circuit_through_the_door_and_plays_it() {
        let (desk, mut voice) = voice(false);
        let mut block = [1.0_f32; 256];
        // Nothing to play: silence.
        voice.fill(&mut block, 2);
        assert!(block.iter().all(|sample| *sample == 0.0));
        // A steady volt through two equal resistors, two volts full scale.
        let signal = Arc::new(vec![1.0; 480]);
        *desk.door.lock().unwrap() = (
            true,
            Some(Box::new(Playing::new(divider(), &[], signal, 2.0))),
        );
        // Not asked to play yet: taken, and silent.
        voice.fill(&mut block, 2);
        assert!(block.iter().all(|sample| *sample == 0.0));
        assert!(!desk.door.lock().unwrap().0);
        desk.playing.store(true, Ordering::Relaxed);
        for _ in 0..8 {
            voice.fill(&mut block, 2);
        }
        assert!((block[254] - 0.25).abs() < 1e-6 && block[254] == block[255]);
        assert_eq!(desk.blocks.load(Ordering::Relaxed), 8);
        assert_eq!(desk.frames.load(Ordering::Relaxed), 128);
        assert_eq!(desk.clipped.load(Ordering::Relaxed), 0);
        let peak = f64::from_bits(desk.out_peak.load(Ordering::Relaxed));
        // The meter saw the step the signal starts with, too: the
        // trapezoidal rule goes over a step by a little.
        assert!((0.25..0.3).contains(&peak), "{peak}");
        // Another is put in: the first comes back to be freed.
        let louder = Arc::new(vec![8.0; 480]);
        *desk.door.lock().unwrap() = (
            true,
            Some(Box::new(Playing::new(divider(), &[], louder, 2.0))),
        );
        for _ in 0..8 {
            voice.fill(&mut block, 2);
        }
        assert!(desk.door.lock().unwrap().1.is_some());
        // Four volts against two is over full scale: the limiter holds
        // it at its ceiling, and no command is there to say otherwise.
        #[allow(clippy::cast_possible_truncation)]
        let ceiling = CEILING as f32;
        assert!((block[255] - ceiling).abs() < 1e-6, "{}", block[255]);
        assert!(block.iter().all(|sample| sample.abs() <= ceiling + 1e-6));
        assert!(desk.clipped.load(Ordering::Relaxed) > 0);
        let (mean, least) = before(&divider(), &[], &Arc::new(vec![0.5; 480]));
        assert!(least > 0.0 && mean >= least);
    }

    /// The output takes from the line once as much waits there as
    /// should; too little is a gap, which is counted, and the line is
    /// let fill again. A round is played from the side that is to be
    /// heard, round and round, and from the other once that is.
    #[test]
    fn the_output_takes_what_was_made_ahead_and_too_little_is_a_gap() {
        let desk = Arc::new(Desk::new(false));
        let mut taker = Taker::new(&desk);
        let line = &desk.line;
        line.depth.store(256, Ordering::Relaxed);
        desk.playing.store(true, Ordering::Relaxed);
        // Each sample is its own number in the stream.
        let push = |count: usize| {
            #[allow(clippy::cast_precision_loss)]
            let next: Vec<f32> = (0..count)
                .map(|n| (line.wrote.load(Ordering::Relaxed) + n) as f32)
                .collect();
            line.push(&next);
        };
        let mut block = [9.0_f32; 256];
        // Too little waits: silence, and nothing of it is taken.
        push(128);
        taker.take(&mut block, 2);
        assert!(block.iter().all(|sample| *sample == 0.0));
        assert_eq!(line.waiting(), 128);
        // Enough: from its first sample, the same in each channel.
        push(128);
        taker.take(&mut block, 2);
        assert_eq!(
            (block[0], block[1], block[254], block[255]),
            (0.0, 0.0, 127.0, 127.0)
        );
        taker.take(&mut block, 2);
        assert_eq!((block[0], block[255]), (128.0, 255.0));
        assert_eq!(line.gaps.load(Ordering::Relaxed), 0);
        // It ran dry in the middle of a block: what there is, silence
        // after it, a gap, and nothing more until it has filled again.
        push(64);
        taker.take(&mut block, 2);
        assert_eq!((block[126], block[128], block[255]), (319.0, 0.0, 0.0));
        assert_eq!(line.gaps.load(Ordering::Relaxed), 1);
        push(128);
        taker.take(&mut block, 2);
        assert!(block.iter().all(|sample| *sample == 0.0));
        assert_eq!(line.gaps.load(Ordering::Relaxed), 1);
        push(128);
        taker.take(&mut block, 2);
        assert_eq!(block[0], 320.0);
        // Stopped: what waits is not played when it starts again.
        push(512);
        desk.playing.store(false, Ordering::Relaxed);
        taker.take(&mut block, 2);
        assert!(block.iter().all(|sample| *sample == 0.0));
        assert_eq!(line.waiting(), 0);
        desk.playing.store(true, Ordering::Relaxed);

        // A round of 200 samples, far under full scale: nothing until
        // it is asked to play a side, and then from the place it was
        // asked to.
        let round = Arc::new(Round::new(200));
        let side = |side: usize, at: usize| {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let sample = (0.1 * (std::f64::consts::TAU * at as f64 / 200.0).sin()) as f32
                + 0.3 * side as f32;
            sample
        };
        for at in 0..200 {
            round.sides[0][at].store(side(0, at).to_bits(), Ordering::Relaxed);
            round.sides[1][at].store(side(1, at).to_bits(), Ordering::Relaxed);
        }
        line.play_round(Some(Arc::clone(&round)));
        taker.take(&mut block, 2);
        assert!(block.iter().all(|sample| *sample == 0.0));
        assert_eq!(round.on.load(Ordering::Relaxed), NONE);
        let go = |serial, side, from| {
            let to = Some(To {
                side,
                from,
                soft: false,
            });
            round
                .asked
                .store(asked(Ask { serial, to }), Ordering::Release);
        };
        go(1, 0, 10);
        taker.take(&mut block, 2);
        assert_eq!((block[0], block[254]), (side(0, 10), side(0, 137)));
        assert_eq!(
            (
                round.on.load(Ordering::Relaxed),
                round.at.load(Ordering::Relaxed),
                round.seen.load(Ordering::Relaxed)
            ),
            (0, 138, 1)
        );
        // Round its end, and on.
        taker.take(&mut block, 2);
        assert_eq!(
            (block[0], block[122], block[124], block[254]),
            (side(0, 138), side(0, 199), side(0, 0), side(0, 65))
        );
        // Asked to go over to the other side at a place: on the one up
        // to it, on the other from it, with nothing between.
        go(2, 1, 100);
        taker.take(&mut block, 2);
        assert_eq!(
            (block[0], block[66], block[68], block[254]),
            (side(0, 66), side(0, 99), side(1, 100), side(1, 193))
        );
        assert_eq!(round.on.load(Ordering::Relaxed), 1);
        // What was made of that side ends where it reads, and what is
        // there from before is a quarter of full scale higher: the
        // step is taken out over a few milliseconds, and no sample is
        // far from the last.
        for at in (196..200).chain(0..100) {
            round.sides[1][at].store((side(1, at) + 0.25).to_bits(), Ordering::Relaxed);
        }
        round.ends[1].store(196, Ordering::Release);
        let mut some = [0.0_f32; 200];
        taker.take(&mut some, 2);
        assert_eq!((some[0], some[2]), (side(1, 194), side(1, 195)));
        let steepest = some
            .chunks(2)
            .zip(some.chunks(2).skip(1))
            .map(|(one, next)| (next[0] - one[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(steepest > 0.0 && steepest < 0.01, "{steepest}");
        // On its way up to what is there.
        assert!(some[4] < side(1, 196) + 0.01, "{}", some[4]);
        assert!(some[198] > side(1, 93) + 0.05 && some[198] < side(1, 93) + 0.25);
        // The line again: the round is let go of, and the line fills.
        line.play_round(None);
        taker.take(&mut block, 2);
        assert!(block.iter().all(|sample| *sample == 0.0));
    }

    /// What comes in is read a block at a time with a little in hand;
    /// too little is silence and a new start, and far too much loses
    /// its oldest.
    #[test]
    fn the_input_is_read_in_step_or_is_said_not_to_be() {
        let ring = Arc::new(Ring::new());
        let mut reader = Reader {
            ring: Arc::clone(&ring),
            read: 0,
            primed: false,
        };
        // Each sample is its own number in the stream.
        let push = |count: usize| {
            for _ in 0..count {
                #[allow(clippy::cast_precision_loss)]
                ring.push(ring.wrote.load(Ordering::Relaxed) as f32);
            }
        };
        #[allow(clippy::cast_precision_loss)]
        let pushed = || ring.wrote.load(Ordering::Relaxed) as f64;
        let mut block = [9.0; 128];
        // Nothing yet, then too little to start with: silence, no slip.
        assert!(!reader.pull(&mut block));
        push(128);
        assert!(!reader.pull(&mut block));
        assert!(block.iter().all(|sample| *sample == 0.0));
        // Enough: the newest, less a block and half a block in hand.
        push(128);
        assert!(!reader.pull(&mut block));
        assert_eq!((block[0], block[127]), (64.0, 191.0));
        // In step from there on, to the sample.
        for round in 0..100 {
            push(128);
            assert!(!reader.pull(&mut block));
            assert_eq!(block[0], 192.0 + 128.0 * f64::from(round));
        }
        // Nothing came: silence, said, and a new start after it.
        assert!(reader.pull(&mut block));
        assert!(block.iter().all(|sample| *sample == 0.0));
        push(128);
        assert!(!reader.pull(&mut block));
        push(128);
        assert!(!reader.pull(&mut block));
        assert_eq!(block[127], pushed() - 65.0);
        // Far too much: the oldest is dropped, and it is said.
        push(AHEAD + 1024);
        assert!(reader.pull(&mut block));
        assert_eq!(block[127], pushed() - 65.0);
        // And more than the ring holds at once is no different.
        push(3 * RING);
        assert!(reader.pull(&mut block));
        assert_eq!(block[127], pushed() - 65.0);
    }

    /// A sound input goes through the circuit in the signal's place,
    /// with its meters; a round trip down the stand-in for a cable is
    /// found to the sample; and what is played is on the tape.
    #[test]
    fn an_input_is_played_metered_timed_and_taped() {
        let (desk, mut voice) = voice(true);
        let rate = 48_000.0;
        *desk.door.lock().unwrap() = (
            true,
            Some(Box::new(Playing::new(
                divider(),
                &[],
                Arc::new(vec![0.0; 480]),
                4.0,
            ))),
        );
        desk.full_scale.store(2.0_f64.to_bits(), Ordering::Relaxed);
        desk.listen.store(true, Ordering::Relaxed);
        desk.playing.store(true, Ordering::Relaxed);
        let mut block = [0.0_f32; 2 * BLOCK];
        for _ in 0..400 {
            voice.fill(&mut block, 2);
        }
        // The stand-in's sine, a twentieth of full scale, is 0.1 V; half
        // of it comes out of the divider, against 4 V.
        let came = f64::from_bits(desk.in_peak.swap(0, Ordering::Relaxed));
        let went = f64::from_bits(desk.out_peak.swap(0, Ordering::Relaxed));
        assert!((came - HUM.1).abs() < 1e-4, "{came}");
        assert!((went - HUM.1 * 2.0 / 2.0 / 4.0).abs() < 1e-3, "{went}");
        assert_eq!(desk.in_clipped.load(Ordering::Relaxed), 0);
        assert_eq!(desk.slips.load(Ordering::Relaxed), 0);

        // The tape, for a hundred blocks.
        let most = 100 * BLOCK;
        desk.tape.lock().unwrap().fresh = Some(Box::new(Tape {
            frames: Vec::with_capacity(most),
            most,
        }));
        desk.recording.store(true, Ordering::Relaxed);
        for _ in 0..120 {
            voice.fill(&mut block, 2);
        }
        assert_eq!(desk.taped.load(Ordering::Relaxed), most as u64);
        desk.recording.store(false, Ordering::Relaxed);
        desk.tape.lock().unwrap().back = true;
        voice.fill(&mut block, 2);
        let tape = desk.tape.lock().unwrap().done.take().unwrap();
        assert_eq!(tape.frames.len(), most);
        let peak = |which: usize| {
            tape.frames
                .iter()
                .fold(0.0_f32, |peak, frame| peak.max(frame[which].abs()))
        };
        #[allow(clippy::cast_possible_truncation)]
        let hum = HUM.1 as f32;
        assert!((peak(0) - hum).abs() < 1e-4 && (peak(1) - hum / 4.0).abs() < 1e-3);
        let directory = tempfile::TempDir::new().unwrap();
        let file = directory.path().join("tape");
        write_tape(&tape, file.to_str().unwrap()).unwrap();
        assert_eq!(std::fs::read(&file).unwrap().len(), most * 8);

        // The round trip: the probe out, down the cable, and back
        // through the ring, which holds a block and half a block.
        #[allow(clippy::cast_possible_truncation)]
        let probe: Vec<f32> = delay::probe(rate)
            .iter()
            .map(|sample| PROBED * *sample as f32)
            .collect();
        desk.trial.lock().unwrap().fresh = Some(Box::new(Trial {
            of: 7,
            probe: probe.clone(),
            heard: vec![0.0; 24_000 + probe.len()],
            at: 0,
        }));
        let mut loudest = 0.0_f32;
        for _ in 0..300 {
            voice.fill(&mut block, 2);
            loudest = block
                .iter()
                .fold(loudest, |most, sample| most.max(sample.abs()));
        }
        // The probe went out as loud as it is, and not the circuit.
        assert!((loudest - PROBED).abs() < 1e-3, "{loudest}");
        let trial = desk.trial.lock().unwrap().done.take().unwrap();
        let sent: Vec<f64> = trial.probe.iter().map(|s| f64::from(*s)).collect();
        let came: Vec<f64> = trial.heard.iter().map(|s| f64::from(*s)).collect();
        let found = delay::found(&sent, &came).unwrap();
        assert_eq!(found.samples, CABLE + BLOCK + BLOCK / 2);
        assert!(found.clear(), "{found:?}");
        assert_eq!(trial.of, 7);
    }

    /// A clipper behind a potentiometer and a capacitor: it remembers,
    /// it bends, and its knob changes how much.
    fn clipper() -> Compiled {
        let deck = Deck::read(
            "V_in in 0 DC 0 AC 1\nR1 in a 2.2e3\nC1 a b 100n\nRV1_hi b w 5e4\nRV1_lo w 0 5e4\n\
             R2 w c 4.7e3\nD1 c 0 DA\nD2 0 c DA\nC2 c 0 10n\nR3 c out 1e4\nR4 out 0 1e5\n\
             .model DA D(IS=2.5n N=1.75 RS=0.6 CJO=4p)\n",
            &Hints {
                input: "V_in",
                ..Hints::default()
            },
        );
        compile(
            &deck,
            &Wanted {
                rate: 48_000.0,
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
        .unwrap()
    }

    /// What is asked of the output goes through one number whole.
    #[test]
    fn what_the_output_is_asked_is_one_number() {
        for to in [
            None,
            Some(To {
                side: 1,
                from: (1 << PLACE) - 1,
                soft: true,
            }),
            Some(To {
                side: 0,
                from: 12_345,
                soft: false,
            }),
        ] {
            let asking = Ask {
                serial: 0xfedc_ba98,
                to,
            };
            assert_eq!(ask(asked(asking)), asking);
        }
    }

    /// A circuit a quarter slower than the sound, its signal's round
    /// worked out ahead, with the thread that makes and the output's
    /// callback stepped here by turns: five blocks heard for four made.
    /// The first sound comes before the round is whole; a knob turned
    /// is heard after a fraction of what the round takes to make, as
    /// late as is said; and from there what is heard is, sample for
    /// sample, what the circuit gives through the limiter when it is
    /// played without a break and the knob is turned at that place.
    #[test]
    fn a_knob_turned_on_a_round_is_heard_soon_and_is_the_circuit_s_own_run_from_there() {
        const LENGTH: usize = 7001;
        const SHARE: f64 = 1.25;
        let signal: Arc<Vec<f64>> = Arc::new(
            (0..LENGTH)
                .map(|n| {
                    #[allow(clippy::cast_precision_loss)]
                    let along = n as f64 / LENGTH as f64;
                    let turn = 2.0 * std::f64::consts::PI * along;
                    3.0 * (3.0 * turn).sin() * (41.0 * turn).sin() + 0.5 * (173.0 * turn).sin()
                })
                .collect(),
        );
        // A quarter of a volt is full scale: the limiter works.
        let playing = |desk: &Arc<Desk>| {
            desk.positions[0].store(0.3_f64.to_bits(), Ordering::Relaxed);
            *desk.door.lock().unwrap() = (
                true,
                Some(Box::new(Playing::new(
                    clipper(),
                    &[0.3],
                    Arc::clone(&signal),
                    0.25,
                ))),
            );
            desk.playing.store(true, Ordering::Relaxed);
        };
        let turn = |desk: &Arc<Desk>, position: f64| {
            desk.positions[0].store(position.to_bits(), Ordering::Relaxed);
            desk.turned.fetch_add(1, Ordering::Release);
        };
        let (desk, mut voice) = self::voice(false);
        playing(&desk);
        voice.takes();
        let round = Arc::new(Round::new(LENGTH));
        desk.line.play_round(Some(Arc::clone(&round)));
        let mut making = Making {
            round: Arc::clone(&round),
            plan: Plan::new(LENGTH, 0, voice.current.as_ref().unwrap().runtime.weighs()),
            turned: 0,
            taken: voice.taken,
            trial: None,
            rests: None,
            cold: 0,
        };
        let mut taker = Taker::new(&desk);
        let (slack, late) = (2 * BLOCK, 4 * BLOCK);
        let mut heard: Vec<f32> = Vec::new();
        // Where each block heard began, and the side it ended on.
        let mut blocks: Vec<(usize, usize)> = Vec::new();
        let mut made = 0;
        let mut due = 0.0;
        let mut runs = |samples: usize, heard: &mut Vec<f32>, blocks: &mut Vec<(usize, usize)>| {
            for _ in 0..samples.div_ceil(BLOCK) {
                due += 1.0 / SHARE;
                while due >= 1.0 && making.step(&mut voice, SHARE, slack, late).is_some() {
                    due -= 1.0;
                    made += 1;
                }
                due = due.min(1.0);
                let mut block = [0.0_f32; BLOCK];
                let at = round.at.load(Ordering::Relaxed);
                taker.take(&mut block, 1);
                heard.extend_from_slice(&block);
                blocks.push((at, round.on.load(Ordering::Relaxed)));
            }
            made
        };
        let made = runs(6 * LENGTH, &mut heard, &mut blocks);
        // Two rounds are made and no more. Sound came before the first
        // was whole, and the limiter held it under its ceiling.
        assert_eq!(made, (2 * LENGTH).div_ceil(BLOCK));
        let first = heard.iter().position(|sample| *sample != 0.0).unwrap();
        assert!(first < LENGTH / 2, "{first}");
        assert!(desk.sounding.load(Ordering::Relaxed));
        assert_eq!(desk.togo.load(Ordering::Relaxed), 0);
        #[allow(clippy::cast_possible_truncation)]
        let ceiling = CEILING as f32;
        let loudest = heard.iter().fold(0.0_f32, |most, x| most.max(x.abs()));
        assert!((loudest - ceiling).abs() < 1e-6, "{loudest}");
        assert!(desk.clipped.load(Ordering::Relaxed) > 0);
        assert!(blocks.iter().all(|(_, side)| *side == 0 || *side == NONE));

        // The knob is turned where what is heard is not just far
        // enough behind where the round's making ended for it to be
        // turned there: the circuit is put back for it.
        let ended = made * BLOCK % LENGTH;
        while (1500..4500).contains(&((ended + LENGTH - round.at.load(Ordering::Relaxed)) % LENGTH))
        {
            runs(BLOCK, &mut heard, &mut blocks);
        }
        let said = desk.later.load(Ordering::Relaxed) as usize;
        let turned = heard.len();
        turn(&desk, 0.9);
        runs(BLOCK, &mut heard, &mut blocks);
        assert!(desk.togo.load(Ordering::Relaxed) > 0);
        runs(4 * LENGTH, &mut heard, &mut blocks);
        assert_eq!(desk.togo.load(Ordering::Relaxed), 0);
        // Where it went over to the other side: in the first block that
        // ended on it, at the place it was asked to.
        let block = blocks.iter().position(|(_, side)| *side == 1).unwrap();
        let from = ask(round.asked.load(Ordering::Relaxed)).to.unwrap().from;
        let over = block * BLOCK + (from + LENGTH - blocks[block].0) % LENGTH;
        assert!(over >= block * BLOCK && over < (block + 1) * BLOCK);
        let after = over - turned;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let was = (SHARE * LENGTH as f64) as usize;
        assert!(after < was / 2, "{after} samples, and it was {was}");
        assert!(
            after <= said + LENGTH / 16 && after + LENGTH / 16 >= said,
            "heard after {after} samples, said {said}"
        );

        // The same circuit played without a break: block by block from
        // the round's beginning to that place, the knob turned there,
        // and on.
        let (other, mut plain) = self::voice(false);
        playing(&other);
        let to = (1..=(2 * LENGTH).div_ceil(BLOCK))
            .find(|blocks| blocks * BLOCK % LENGTH == from)
            .expect("a block of the round ended at that place");
        let mut block = [0.0_f32; BLOCK];
        for _ in 0..to {
            plain.fill(&mut block, 1);
        }
        turn(&other, 0.9);
        let mut run: Vec<f32> = Vec::new();
        while run.len() < LENGTH {
            plain.fill(&mut block, 1);
            run.extend_from_slice(&block);
        }
        for (n, (heard, run)) in heard[over..].iter().zip(&run[..LENGTH]).enumerate() {
            assert_eq!(
                heard.to_bits(),
                run.to_bits(),
                "{n} samples on: {heard} heard, {run} played without a break"
            );
        }
        // And the limiter was at work in that round too.
        let loudest = run.iter().fold(0.0_f32, |most, x| most.max(x.abs()));
        assert!((loudest - ceiling).abs() < 1e-6, "{loudest}");
    }
}
