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
//! play | stop | quit
//! ```
//!
//! The callback waits for nothing: it takes a new circuit only if the
//! door to it is open that instant (`try_lock`), reads knobs from
//! atomics, allocates and frees nothing (what it stops playing it hands
//! back through the same door), and counts its own time.

use std::io::{BufRead, Read, Write};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use daudio_live::{Compiled, Runtime};
use serde_json::json;

/// The most controls a circuit's knobs are passed for.
const KNOBS: usize = 64;
/// The most samples the runtime is given at once.
const MOST: usize = 4096;
/// A block of the engine that plays into nothing.
const BLOCK: usize = 128;

/// A circuit and the signal that goes round through it.
struct Playing {
    runtime: Runtime,
    input: Arc<Vec<f64>>,
    at: usize,
    /// The volts that are full scale going out.
    scale: f64,
    into: Vec<f64>,
    out: Vec<f64>,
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
        }
    }

    /// The next samples, as volts.
    fn next(&mut self, frames: usize) -> &[f64] {
        for sample in &mut self.into[..frames] {
            *sample = self.input[self.at];
            self.at = if self.at + 1 == self.input.len() {
                0
            } else {
                self.at + 1
            };
        }
        self.runtime
            .process(&self.into[..frames], &mut self.out[..frames]);
        &self.out[..frames]
    }
}

/// What the callback and the rest of the process share.
struct Desk {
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
}

/// The callback's own.
struct Voice {
    desk: Arc<Desk>,
    current: Option<Box<Playing>>,
    seen: u64,
    rate: f64,
}

impl Voice {
    /// Fills one block of the device's: `channels` samples a frame, the
    /// same in each.
    fn fill(&mut self, out: &mut [f32], channels: usize) {
        let began = Instant::now();
        let desk = &self.desk;
        if let Ok(mut door) = desk.door.try_lock()
            && door.0
        {
            std::mem::swap(&mut self.current, &mut door.1);
            door.0 = false;
        }
        let frames = out.len() / channels.max(1);
        let playing = desk.playing.load(Ordering::Relaxed);
        let Some(current) = self.current.as_mut().filter(|_| playing) else {
            out.fill(0.0);
            return;
        };
        let turned = desk.turned.load(Ordering::Acquire);
        if turned != self.seen {
            self.seen = turned;
            for control in 0..current.runtime.controls().min(KNOBS) {
                let position = f64::from_bits(desk.positions[control].load(Ordering::Relaxed));
                current.runtime.set(control, position);
            }
        }
        let gain = 1.0 / current.scale;
        let mut clipped = 0;
        let mut done = 0;
        while done < frames {
            let now = (frames - done).min(MOST);
            let volts = current.next(now);
            for (frame, volt) in out[done * channels..(done + now) * channels]
                .chunks_mut(channels)
                .zip(volts)
            {
                let mut sample = volt * gain;
                if !(-1.0..=1.0).contains(&sample) {
                    sample = if sample > 1.0 {
                        1.0
                    } else if sample < -1.0 {
                        -1.0
                    } else {
                        0.0
                    };
                    clipped += 1;
                }
                #[allow(clippy::cast_possible_truncation)]
                frame.fill(if desk.silent { 0.0 } else { sample as f32 });
            }
            done += now;
        }
        let took = u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX);
        desk.nanos.fetch_add(took, Ordering::Relaxed);
        desk.blocks.fetch_add(1, Ordering::Relaxed);
        desk.worst.fetch_max(took, Ordering::Relaxed);
        desk.clipped.fetch_add(clipped, Ordering::Relaxed);
        desk.frames.store(frames as u64, Ordering::Relaxed);
        let solved = current.runtime.solved();
        desk.over
            .store(current.runtime.model().over as u64, Ordering::Relaxed);
        desk.solved[0].fetch_add(solved.steps, Ordering::Relaxed);
        desk.solved[1].fetch_add(solved.iterations, Ordering::Relaxed);
        desk.solved[2].fetch_max(u64::from(solved.worst), Ordering::Relaxed);
        desk.solved[3].fetch_add(solved.held, Ordering::Relaxed);
        #[allow(clippy::cast_precision_loss)]
        if took as f64 > frames as f64 / self.rate * 1e9 {
            desk.overruns.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn say(line: &serde_json::Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// How long a block of 128 samples takes, in microseconds: blocks of the
/// signal through the circuit, one after another for thirty
/// milliseconds, on a copy that is then thrown away.
fn before(model: &Compiled, positions: &[f64], input: &Arc<Vec<f64>>) -> f64 {
    let mut trial = Playing::new(model.clone(), positions, Arc::clone(input), 1.0);
    let began = Instant::now();
    let mut blocks = 0_u32;
    while began.elapsed() < Duration::from_millis(30) {
        for _ in 0..16 {
            trial.next(BLOCK);
            blocks += 1;
        }
    }
    began.elapsed().as_secs_f64() * 1e6 / f64::from(blocks.max(1))
}

/// What keeps the sound going: a device's stream, or a thread that
/// keeps time for none.
enum Going {
    #[cfg(feature = "device")]
    Device(#[allow(dead_code)] cpal::Stream),
    Nothing,
}

/// Starts the callback on nothing: a thread that asks for a block each
/// time one would be due.
fn into_nothing(mut voice: Voice) -> Going {
    std::thread::spawn(move || {
        let mut block = [0.0_f32; BLOCK * 2];
        #[allow(clippy::cast_precision_loss)]
        let lasts = Duration::from_secs_f64(BLOCK as f64 / voice.rate);
        let mut due = Instant::now();
        loop {
            voice.fill(&mut block, 2);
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
fn into_device(desk: &Arc<Desk>) -> Result<(Going, f64, String), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("this computer has no sound output")?;
    let usual = device
        .default_output_config()
        .map_err(|error| format!("the sound output says nothing of itself: {error}"))?;
    // The output's own rate if the engine plays at it, or 48 kHz if the
    // output can.
    let rates = [44_100, 48_000, 88_200, 96_000];
    let chosen = if rates.contains(&usual.sample_rate())
        && usual.sample_format() == cpal::SampleFormat::F32
    {
        usual
    } else {
        device
            .supported_output_configs()
            .map_err(|error| format!("the sound output says nothing of itself: {error}"))?
            .filter(|range| range.sample_format() == cpal::SampleFormat::F32)
            .find_map(|range| range.try_with_sample_rate(48_000))
            .ok_or("the sound output takes no 48 kHz in floating point")?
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
    let mut voice = Voice {
        desk: Arc::clone(desk),
        current: None,
        seen: 0,
        rate,
    };
    let late = Arc::clone(desk);
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| voice.fill(data, channels),
            move |error: cpal::Error| {
                // The output ran dry: a block that came late.
                if matches!(error.kind(), cpal::ErrorKind::Xrun) {
                    late.overruns.fetch_add(1, Ordering::Relaxed);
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
fn into_device(_: &Arc<Desk>) -> Result<(Going, f64, String), String> {
    Err("this daudio was built without a way to the sound output".to_owned())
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
    let desk = Arc::new(Desk {
        door: Mutex::new((false, None)),
        positions: std::array::from_fn(|_| AtomicU64::new(0)),
        turned: AtomicU64::new(0),
        playing: AtomicBool::new(false),
        silent: device == "silent",
        nanos: AtomicU64::new(0),
        blocks: AtomicU64::new(0),
        worst: AtomicU64::new(0),
        overruns: AtomicU64::new(0),
        clipped: AtomicU64::new(0),
        over: AtomicU64::new(0),
        solved: [const { AtomicU64::new(0) }; 4],
        frames: AtomicU64::new(BLOCK as u64),
    });
    let started = match device {
        "none" => Ok((
            into_nothing(Voice {
                desk: Arc::clone(&desk),
                current: None,
                seen: 0,
                rate: 48_000.0,
            }),
            48_000.0,
            "nothing: no sound is made".to_owned(),
        )),
        "default" | "silent" => into_device(&desk),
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

    // What a block took before sound started, for every line after.
    let measured = Arc::new(AtomicU64::new(f64::NAN.to_bits()));
    {
        let desk = Arc::clone(&desk);
        let measured = Arc::clone(&measured);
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
                let before = f64::from_bits(measured.load(Ordering::Relaxed));
                #[allow(clippy::cast_precision_loss)]
                say(&json!({
                    "state": "playing",
                    "block": desk.frames.load(Ordering::Relaxed),
                    "mean": if blocks == 0 { 0.0 } else { nanos as f64 / blocks as f64 / 1e3 },
                    "worst": worst as f64 / 1e3,
                    "overruns": desk.overruns.load(Ordering::Relaxed),
                    "clipped": desk.clipped.load(Ordering::Relaxed),
                    "over": desk.over.load(Ordering::Relaxed),
                    "solver": if steps == 0 { json!(null) } else { json!(taken as f64 / steps as f64) },
                    "most": most,
                    "held": desk.solved[3].load(Ordering::Relaxed),
                    "before": if before.is_finite() { json!(before) } else { json!(null) },
                }));
            }
        });
    }

    // The signal last loaded, for a circuit put in the place of another.
    let mut held: Option<(Arc<Vec<f64>>, f64)> = None;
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
                    let (signal, scale, model) = if word == "load" {
                        let at: f64 = number(words.next(), "the rate")?;
                        if (at - rate).abs() > 0.5 {
                            return Err(format!(
                                "the circuit was compiled for {at} samples a second, and the \
                                 output runs at {rate}"
                            ));
                        }
                        let scale: f64 = number(words.next(), "the scale")?;
                        let model: usize = number(words.next(), "the model's length")?;
                        let signal: usize = number(words.next(), "the signal's length")?;
                        let model = bytes(&mut input, model)?;
                        let signal: Vec<f64> = bytes(&mut input, signal)?
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|four| f64::from(f32::from_le_bytes(*four)))
                            .collect();
                        if signal.len() < 2 || scale.is_nan() || scale <= 0.0 {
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
                        measured.store(
                            before(&model, &positions, &signal).to_bits(),
                            Ordering::Relaxed,
                        );
                    }
                    for (control, position) in positions.iter().enumerate() {
                        desk.positions[control].store(position.to_bits(), Ordering::Relaxed);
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
                    Ok(Some(json!({ "loaded": true })))
                }
                Some("set") => {
                    let control: usize = number(words.next(), "the control")?;
                    let position: f64 = number(words.next(), "the position")?;
                    if control < KNOBS && position.is_finite() {
                        desk.positions[control].store(position.to_bits(), Ordering::Relaxed);
                        desk.turned.fetch_add(1, Ordering::Release);
                    }
                    Ok(None)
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
    use daudio_live::{Deck, Hints, Wanted, compile};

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

    /// The callback plays what is put behind the door, in every channel,
    /// against full scale, and hands back what it played before.
    #[test]
    fn the_callback_takes_a_circuit_through_the_door_and_plays_it() {
        let desk = Arc::new(Desk {
            door: Mutex::new((false, None)),
            positions: std::array::from_fn(|_| AtomicU64::new(0)),
            turned: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            silent: false,
            nanos: AtomicU64::new(0),
            blocks: AtomicU64::new(0),
            worst: AtomicU64::new(0),
            overruns: AtomicU64::new(0),
            clipped: AtomicU64::new(0),
            over: AtomicU64::new(0),
            solved: [const { AtomicU64::new(0) }; 4],
            frames: AtomicU64::new(0),
        });
        let mut voice = Voice {
            desk: Arc::clone(&desk),
            current: None,
            seen: 0,
            rate: 48_000.0,
        };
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
        // Four volts against two is over full scale, and held to it.
        assert_eq!(block[255], 1.0);
        assert!(desk.clipped.load(Ordering::Relaxed) > 0);
        assert!(before(&divider(), &[], &Arc::new(vec![0.5; 480])) > 0.0);
    }
}
