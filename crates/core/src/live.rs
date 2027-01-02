//! Live play (`docs/live.md`): what is asked to be played through the
//! circuit's live model, and what whoever plays it says of it.
//!
//! As with a playback, the backend holds what is asked, in memory only,
//! and the analysis pane does it: a command and a button send the same
//! [`LiveOp`], so what a command says is playing is what the pane was
//! asked.

use serde::{Deserialize, Serialize};

use crate::ProjectPath;
use crate::analysis::{Amount, Signal};
use crate::circuit::Termination;

/// A sound input of this computer, played through the circuit as it
/// comes: a guitar in an audio interface.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// The voltage a full-scale sample of the input stands for. It is
    /// the interface's and its gain knob's, which nothing here can
    /// read: 1 V if it is not said, and said to be assumed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_scale: Option<Amount>,
    /// Which channel of the input, from 1; the first if it is not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u32>,
    /// A sound input by a part of its name, for the native engine; the
    /// computer's usual one if it is not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// What to model between the input and the circuit, as an analysis
    /// writes a `driver`: a pickup and its cable. What the circuit's
    /// own input says, if it is not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<Termination>,
    /// What the circuit's output drives, as an analysis writes a `load`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<Termination>,
}

/// The voltage full scale of an input is taken to stand for when nobody
/// says.
pub const ASSUMED: f64 = 1.0;

/// What goes into the circuit: a signal as an analysis writes it (the
/// generator's, a sound of the library, a clip), gone round for as long
/// as it plays; or a sound input, as it comes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<Signal>,
    /// A sound input in the signal's place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Input>,
    /// How much of it is gone round; all of a sound, and what the
    /// generator makes for a render, if it is not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<Amount>,
    /// What plays it: `wasm`, the analysis pane, if it is not said; or
    /// `native`, a process of the backend's through this computer's
    /// sound output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    /// How many times a sample the model steps: 1, 2, 4, 8 or 16. What is
    /// advised for the circuit, if it is not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<usize>,
}

/// How many times a sample a model may step.
pub const OVER: [usize; 5] = [1, 2, 4, 8, 16];

/// The top of the band a live model is judged in, in hertz: its gain
/// against ngspice's from 20 Hz to this, and the harmonics of a sine it
/// bends as far as this. Ours: what is heard.
pub const JUDGED_TO: f64 = 20_000.0;

/// The fewest samples a second live play takes. Ours: the least a sound
/// card usually gives. Half the rate has to be above [`JUDGED_TO`], and
/// by enough that a model which steps more than once a sample can
/// bring its sound up to the rate it steps at and back with everything
/// up to there as it was: the nearer half the rate is, the longer the
/// filters that takes, without end.
pub const RATE_LEAST: f64 = 44_100.0;

/// The most samples a second live play takes. Ours: the fastest a sound
/// interface gives, and what keeps the signal that goes round, thirty
/// seconds of it at most, a size a computer holds.
pub const RATE_MOST: f64 = 768_000.0;

/// The rates a sound card usually gives, of those live play takes: what
/// is named where one is to be chosen, and the second what is played at
/// where nobody says. Live play takes any rate between; these are no
/// list of the ones it takes.
pub const RATES: [f64; 6] = [44_100.0, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0];

/// Why live play does not take a rate, with the nearest it does; nothing
/// for one it takes. It takes any from [`RATE_LEAST`] to [`RATE_MOST`]:
/// a model at 32 kHz has nothing between 16 and 20 kHz to be held to
/// ngspice by, and what it was said to meet would not be what every
/// other model is said to meet.
pub fn rate_problem(rate: f64) -> Option<String> {
    if rate.is_finite() && (RATE_LEAST..=RATE_MOST).contains(&rate) {
        return None;
    }
    let nearest = if rate.is_finite() && rate > RATE_MOST {
        RATE_MOST
    } else {
        RATE_LEAST
    };
    let asked = if rate.is_finite() {
        format!("{rate} samples a second")
    } else {
        "a rate that is no number".to_owned()
    };
    Some(format!(
        "live play does not take {asked}: it takes any rate from {RATE_LEAST} to {RATE_MOST}, \
         since a model is held to ngspice up to {JUDGED_TO} Hz and half the rate must be far \
         enough above that, and both ends are limits of ours; the nearest it takes is {nearest}"
    ))
}

/// The rate live play takes that is nearest a sound output's own, of
/// those the output gives: its own where live play takes it, then the
/// nearest of the usual ones ([`RATES`]) it gives, then the least it
/// gives that live play takes. `gives` is the spans of rates the output
/// says it runs at, each from its least to its most. An output none of
/// whose rates live play takes is refused with what it gives.
pub fn rate_of_output(own: u32, gives: &[(u32, u32)]) -> Result<u32, String> {
    let taken = |rate: u32| rate_problem(f64::from(rate)).is_none();
    let given = |rate: u32| {
        gives
            .iter()
            .any(|(least, most)| (*least..=*most).contains(&rate))
    };
    if taken(own) && given(own) {
        return Ok(own);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mut usual: Vec<u32> = RATES.iter().map(|rate| *rate as u32).collect();
    usual.sort_by_key(|rate| rate.abs_diff(own));
    if let Some(rate) = usual.into_iter().find(|rate| given(*rate)) {
        return Ok(rate);
    }
    // No usual rate: the least of a span that live play takes.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let least = RATE_LEAST as u32;
    if let Some(rate) = gives
        .iter()
        .filter_map(|(from, to)| {
            let rate = (*from).max(least);
            (rate <= *to && taken(rate)).then_some(rate)
        })
        .min_by_key(|rate| rate.abs_diff(own))
    {
        return Ok(rate);
    }
    let spans: Vec<String> = gives
        .iter()
        .map(|(least, most)| {
            if least == most {
                format!("{least}")
            } else {
                format!("{least} to {most}")
            }
        })
        .collect();
    Err(format!(
        "the sound output runs at {own} samples a second and gives {} in floating point; {}",
        if spans.is_empty() {
            "no rate".to_owned()
        } else {
            spans.join(", ")
        },
        rate_problem(f64::from(own)).unwrap_or_else(|| format!(
            "live play takes any rate from {RATE_LEAST} to {RATE_MOST}, and it gives none of \
             them"
        ))
    ))
}

/// The engines there are.
pub const ENGINES: [&str; 2] = ["wasm", "native"];

impl Asked {
    pub fn native(&self) -> bool {
        self.engine.as_deref() == Some("native")
    }

    /// What is wrong with it, apart from its signal.
    pub fn problem(&self) -> Option<String> {
        match (&self.signal, &self.input) {
            (None, None) => {
                return Some(
                    "nothing is said to go in: a `signal`, or an `input` for this computer's \
                     sound input"
                        .to_owned(),
                );
            }
            (Some(_), Some(_)) => {
                return Some(
                    "a `signal` and an `input` are both said: one goes into the circuit at a time"
                        .to_owned(),
                );
            }
            _ => {}
        }
        if self.input.is_some() && self.time.is_some() {
            return Some("an input is played as it comes: it has no `time`".to_owned());
        }
        if let Some(Input {
            channel: Some(0), ..
        }) = &self.input
        {
            return Some("an input's channels are counted from 1".to_owned());
        }
        match self.engine.as_deref() {
            Some(engine) if !ENGINES.contains(&engine) => Some(format!(
                "the engine is {engine}, and there are {}",
                ENGINES.join(" and ")
            )),
            _ => match self.over {
                Some(over) if !OVER.contains(&over) => Some(format!(
                    "a model steps 1, 2, 4, 8 or 16 times a sample, not {over}"
                )),
                _ => None,
            },
        }
    }

    /// `sine 1kHz -10dBV`, `the sound test-tone`, `the clip riff.wav`.
    pub fn said(&self) -> String {
        let signal = match (&self.signal, &self.input) {
            (_, Some(input)) => match (&input.full_scale, input.channel) {
                (Some(volts), Some(channel)) => {
                    format!("the sound input, channel {channel}, full scale {}", volts.0)
                }
                (Some(volts), None) => format!("the sound input, full scale {}", volts.0),
                (None, Some(channel)) => format!("the sound input, channel {channel}"),
                (None, None) => "the sound input".to_owned(),
            },
            (Some(Signal::Generator(generated)), _) => generated.said(),
            (Some(Signal::Sound { name, .. }), _) => format!("the sound {name}"),
            (Some(Signal::Clip { file, .. }), _) => format!("the clip {file}"),
            _ => "a signal".to_owned(),
        };
        let by = if self.native() {
            " by the native engine"
        } else {
            ""
        };
        match &self.time {
            Some(time) => format!("{signal} for {}{by}", time.0),
            None => format!("{signal}{by}"),
        }
    }
}

/// A change to what is played live.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
// One at a time, on its way to the backend: its size is no matter.
#[allow(clippy::large_enum_variant)]
pub enum LiveOp {
    Start(Asked),
    Stop,
    /// Time the round trip of what plays: a probe out of the sound
    /// output, and how long until it is in the sound input.
    Latency,
    /// Start keeping what goes in and what comes out.
    Record,
    /// Stop, and write what was kept as two clips of the project,
    /// `NAME-in.wav` and `NAME-out.wav`.
    Keep {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
}

/// The most that is recorded at once, in seconds.
pub const RECORDED: f64 = 120.0;

/// A round trip that was timed, or was not.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trip {
    /// Which asking to time it is of.
    pub of: u64,
    /// How many samples after the probe went out it came in, where it
    /// was found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub samples: Option<u32>,
    /// How far the probe stood above the rest of what was heard, as
    /// `daudio-dsp` says it (`delay::Delay::stands`), and how well what
    /// was heard there agrees with the probe (`strength`).
    #[serde(default)]
    pub stands: f64,
    #[serde(default)]
    pub agrees: f64,
    /// Why there is no figure, where something else stopped it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

/// What a browser says of its own delays, in seconds. Said as what it
/// says: none of it is measured.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Claimed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<f64>,
}

/// What was written of a recording, or why nothing was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// Which asking to keep it is of.
    pub of: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    pub said: String,
}

/// `-12.3 dBFS`, or `silence`.
pub fn dbfs(of_full_scale: f64) -> String {
    if of_full_scale > 1e-6 {
        format!("{:.1} dBFS", 20.0 * of_full_scale.log10())
    } else {
        "silence".to_owned()
    }
}

/// What a pane says of what it plays, a few times a second.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Heard {
    /// Which asking it is of.
    pub serial: u64,
    /// `loading`, `playing`, `catching up`, `cannot keep up`, `waiting
    /// for a click`, `failed`.
    pub state: String,
    /// What plays it: `wasm` in a page, `native` a process of the
    /// backend's.
    pub engine: String,
    /// What the native engine plays into, in its own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Samples a second.
    pub rate: f64,
    /// How many samples a block is, and so how long it may take.
    pub block: u32,
    /// How long a block took, in microseconds: the mean and the longest
    /// of the last second or so.
    pub mean: f64,
    pub worst: f64,
    /// Blocks that took longer than they last, since it started.
    pub overruns: u64,
    /// How many seconds of what the model made wait between it and the
    /// sound output, where it is made ahead of the output and not in
    /// the output's own callback: what is heard is that much later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<f64>,
    /// How many times the output found too little waiting, and there
    /// was a gap.
    #[serde(default, skip_serializing_if = "is_none")]
    pub gaps: u64,
    /// The signal's whole round worked out ahead, where the model is
    /// slower than the sound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<Round>,
    /// Samples that were over full scale and were held to it.
    pub clipped: u64,
    /// How long a block took before sound started, in microseconds,
    /// where that was measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<f64>,
    /// Timed by a clock whose steps are a millisecond: the mean is of
    /// all the blocks since it started, and no longest is known.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coarse: bool,
    /// How many times a sample the model steps; nothing where whoever
    /// plays does not say.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub over: u32,
    /// What the solver of the devices' equations took of late: its
    /// steps for a step of the model on average, and the most for one.
    /// None for a model with nothing to solve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solver: Option<f64>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub most: u32,
    /// Steps of the model the solver had no answer for within its cap
    /// since it started, which kept the devices' last answer.
    #[serde(default, skip_serializing_if = "is_none")]
    pub held: u64,
    /// What went wrong, where something did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// The sound input that is played, in the words of whoever plays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// The largest sample that came in and that went out of late, of
    /// full scale, as the engine's meters have them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_peak: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_peak: Option<f64>,
    /// Samples that came in at full scale since it started: the input
    /// clipped.
    #[serde(default, skip_serializing_if = "is_none")]
    pub in_clipped: u64,
    /// Blocks for which the input had too little or too much ready
    /// since it started, and silence went in or samples were dropped.
    #[serde(default, skip_serializing_if = "is_none")]
    pub slips: u64,
    /// How many samples later a sound comes out of the model than it
    /// went in: its filters either side of stepping more often.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub delay: u32,
    /// The round trip that was last timed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trip: Option<Trip>,
    /// What a browser says of its own delays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claimed: Option<Claimed>,
    /// How many seconds are recorded so far, while it records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded: Option<f64>,
}

/// A signal's round, worked out ahead of what is heard of it.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Round {
    /// How long the round is, and how long after a knob is turned it
    /// is heard, in seconds: what it takes to make enough of the round
    /// from a place a little ahead of what is heard.
    pub length: f64,
    pub takes: f64,
    /// How long until what is heard is the knobs as they are, while it
    /// is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub togo: Option<f64>,
    /// Whether anything is heard yet: nothing is until enough of the
    /// round is worked out.
    #[serde(default)]
    pub sounding: bool,
    /// What a second of the model's blocks took of what it lasts, the
    /// least and the most of the last few seconds of them, as shares:
    /// what a block takes follows the signal. Where whoever plays says
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<f64>,
    /// How many seconds until its blocks are timed again, where the
    /// round is whole, nothing is made, and the last second timed left
    /// too little spare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again: Option<f64>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(count: &u32) -> bool {
    *count == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_none(count: &u64) -> bool {
    *count == 0
}

impl Heard {
    /// How long a block lasts, in microseconds: what its time is held to.
    pub fn budget(&self) -> f64 {
        f64::from(self.block) / self.rate.max(1.0) * 1e6
    }

    /// `playing at 48000 Hz: a block of 128 samples takes 3.1 us of 2667 (0.1 %), the
    /// longest 40 us; no overruns`.
    pub fn told(&self) -> String {
        let budget = self.budget();
        let by = match &self.device {
            Some(device) => format!("{} into {device}", self.engine),
            None => self.engine.clone(),
        };
        // Until it plays there are no blocks to say anything of.
        if !self.sounds() {
            let mut told = format!("{} at {} Hz by {by}", self.state, self.rate);
            if let Some(before) = self.before {
                told.push_str(&format!(
                    "; a block of 128 samples took {before:.1} us before sound started"
                ));
            }
            if let Some(said) = &self.said {
                told.push_str(&format!("; {said}"));
            }
            return told;
        }
        let share = 100.0 * self.mean / budget.max(1e-9);
        let mut told = if self.coarse {
            // A clock of milliseconds cannot time one block: the mean
            // is the share of blocks a step of it fell in.
            format!(
                "{} at {} Hz by {by}: a block of {} samples takes about {:.1} us of the {budget:.0} \
                 us it lasts ({share:.2} %), the mean of all its blocks by a clock of \
                 milliseconds; {}",
                self.state,
                self.rate,
                self.block,
                self.mean,
                self.in_time(),
            )
        } else {
            format!(
                "{} at {} Hz by {by}: a block of {} samples takes {:.1} us of the {budget:.0} us it \
                 lasts ({share:.2} %), the longest {:.0} us; {}",
                self.state,
                self.rate,
                self.block,
                self.mean,
                self.worst,
                self.in_time(),
            )
        };
        if let Some(before) = self.before {
            told.push_str(&format!("; {before:.1} us before it started"));
        }
        if self.over > 1 {
            told.push_str(&format!("; the model steps {} times a sample", self.over));
        }
        if let Some(solver) = self.solver {
            let held = match self.held {
                0 => "none of them without an answer".to_owned(),
                // Said so that it is not read past: a step that kept
                // the last answer is not the circuit's.
                1 => "1 of them WITHOUT AN ANSWER, which kept the last: what is heard there is \
                      not the circuit"
                    .to_owned(),
                n => format!(
                    "{n} of them WITHOUT AN ANSWER, which kept the last: what is heard there is \
                     not the circuit"
                ),
            };
            told.push_str(&format!(
                "; the devices' equations take {solver:.2} steps of the solver for a step of the \
                 model, {} at most, {held}",
                self.most
            ));
        }
        if self.clipped > 0 {
            told.push_str(&format!(
                "; {} samples held under full scale by the limiter",
                self.clipped
            ));
        }
        for more in [self.levels(), self.round_trip(), self.claims()]
            .into_iter()
            .flatten()
        {
            told.push_str(&format!("; {more}"));
        }
        if let Some(seconds) = self.recorded {
            told.push_str(&format!("; recording, {seconds:.1} s so far"));
        }
        if let Some(said) = &self.said {
            told.push_str(&format!("; {said}"));
        }
        told
    }

    /// Whether there are blocks to say anything of: it plays, in time
    /// or not.
    pub fn sounds(&self) -> bool {
        matches!(
            self.state.as_str(),
            "playing" | "catching up" | "cannot keep up"
        )
    }

    /// Whether what is heard is in time, in a few words: `in time, 5.3
    /// ms after the model made it; no gaps`. Played in the output's own
    /// callback there is no line to wait in, and a block that took
    /// longer than it lasts was late: `no overruns`.
    pub fn in_time(&self) -> String {
        let count = |n: u64, one: &str, many: &str| match n {
            0 => format!("no {many}"),
            1 => format!("1 {one}"),
            n => format!("{n} {many}"),
        };
        if self.state == "cannot keep up" {
            return "it CANNOT KEEP UP, and nothing is played: a sound input cannot be worked \
                    out ahead of what is heard, as a signal that goes round can"
                .to_owned();
        }
        if let Some(round) = &self.round {
            // Under a second in milliseconds: a knob may be heard a
            // twentieth of a second later, and that is not 0.1 s.
            let lasts = |seconds: f64| {
                if seconds < 0.9995 {
                    format!("{:.0} ms", 1e3 * seconds)
                } else {
                    format!("{seconds:.1} s")
                }
            };
            // Why it is played so, by what its blocks were measured to
            // take: slower in every second of them, slower in places,
            // or not slower now and not yet
            // taken to keep up (three seconds in a row under 95 %,
            // `daudio_live::ahead`).
            // The two as they are said: one figure where they round to
            // the same.
            let takes = |least: f64, most: f64| {
                let (least, most) = (
                    format!("{:.0}", 100.0 * least),
                    format!("{:.0}", 100.0 * most),
                );
                if least == most {
                    format!("takes {least} %")
                } else {
                    format!("takes from {least} % to {most} %")
                }
            };
            let why = match (round.least, round.most) {
                (Some(least), Some(most)) if most >= 1.0 && least < 1.0 => format!(
                    "slower than the sound in places (a second of its blocks {} of what it \
                     lasts, as the signal goes), so",
                    takes(least, most)
                ),
                (Some(least), Some(most)) if most < 1.0 => format!(
                    "taken to be slower than the sound, and not yet to keep up (a second of \
                     its blocks {} of what it lasts now, and three in a row under 95 % put \
                     it in time again), so",
                    takes(least, most)
                ),
                // Every second of them took longer than it lasts.
                (Some(least), Some(most)) => format!(
                    "slower than the sound (a second of its blocks {} of what it lasts), so",
                    takes(least, most)
                ),
                _ => "slower than the sound, so".to_owned(),
            };
            let mut ahead = format!(
                "{why} the signal's {:.1} s are worked out ahead and what is heard is read \
                 behind where they are made",
                round.length
            );
            if let Some(again) = round.again {
                ahead.push_str(&format!(
                    "; no block is timed now, and they are timed again in {again:.0} s"
                ));
            }
            return match (round.togo, round.sounding) {
                (Some(togo), false) => format!(
                    "{ahead}; CATCHING UP: nothing is heard yet, and the first sound is in \
                     about {}",
                    lasts(togo)
                ),
                (Some(togo), true) => format!(
                    "{ahead}; CATCHING UP: what is heard is the knobs as they were, and as they \
                     are in about {}",
                    lasts(togo)
                ),
                (None, _) => format!(
                    "{ahead}; what is heard is the knobs as they are, and a knob turned is \
                     heard {} later",
                    lasts(round.takes)
                ),
            };
        }
        match self.ahead {
            Some(ahead) => {
                let mut said = format!(
                    "in time, {:.1} ms after the model made it; {}",
                    1e3 * ahead,
                    count(self.gaps, "gap", "gaps")
                );
                if self.overruns > 0 && self.engine == "native" {
                    said.push_str(&format!(
                        "; {} took longer than they last, which is what the wait is for",
                        count(self.overruns, "block", "blocks")
                    ));
                } else if self.overruns > 0 {
                    // A page plays a model on the audio thread until a
                    // block comes late.
                    said.push_str(&format!(
                        "; {} came late before it was made ahead of the audio thread",
                        count(self.overruns, "block", "blocks")
                    ));
                }
                said
            }
            None => count(self.overruns, "overrun", "overruns"),
        }
    }

    /// `in -18.2 dBFS peak from the sound input, out -6.0 dBFS`.
    pub fn levels(&self) -> Option<String> {
        let out = self.out_peak.map(|peak| format!("out {} peak", dbfs(peak)));
        let Some(name) = &self.input else {
            return out;
        };
        let mut said = match self.in_peak {
            Some(peak) => format!("in {} peak from {name}", dbfs(peak)),
            None => format!("in from {name}"),
        };
        if self.in_clipped > 0 {
            said.push_str(&format!(
                ", THE INPUT CLIPPED ({} samples at full scale): turn the interface's gain down",
                self.in_clipped
            ));
        }
        if let Some(out) = out {
            said.push_str(&format!(", {out}"));
        }
        if self.slips > 0 {
            said.push_str(&format!(
                ", {} blocks for which the input was not in step",
                self.slips
            ));
        }
        Some(said)
    }

    /// `round trip 12.67 ms (608 samples), measured; the model adds 0.81 ms`.
    pub fn round_trip(&self) -> Option<String> {
        let trip = self.trip.as_ref()?;
        let rate = self.rate.max(1.0);
        Some(match (trip.samples, &trip.said) {
            (Some(samples), _) => {
                let mut said = format!(
                    "round trip {:.2} ms ({samples} samples), measured out of the sound output \
                     and back in",
                    1e3 * f64::from(samples) / rate
                );
                if self.delay > 0 {
                    said.push_str(&format!(
                        "; the model adds {:.2} ms ({} samples)",
                        1e3 * f64::from(self.delay) / rate,
                        self.delay
                    ));
                }
                said
            }
            (None, Some(why)) => format!("no round trip was measured: {why}"),
            (None, None) => format!(
                "no round trip was measured: the probe did not come back clearly (what was \
                 heard agrees with it by {:.2} of 1 where a half is asked, and stood {:.1} \
                 above the rest where 8 is asked). Is the sound output connected to the \
                 input, and loud enough?",
                trip.agrees, trip.stands
            ),
        })
    }

    /// `the browser says: 2.7 ms its own, 12.0 ms the output's`.
    pub fn claims(&self) -> Option<String> {
        let claimed = self.claimed?;
        let parts: Vec<String> = [
            (claimed.base, "its own"),
            (claimed.output, "the output's"),
            (claimed.input, "the input's"),
        ]
        .into_iter()
        .filter_map(|(seconds, whose)| {
            seconds
                .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                .map(|seconds| format!("{:.1} ms {whose}", 1e3 * seconds))
        })
        .collect();
        (!parts.is_empty()).then(|| {
            format!(
                "the browser says of its delays, unmeasured: {}",
                parts.join(", ")
            )
        })
    }
}

/// What is asked to be played live, and what was last said of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveState {
    pub project: ProjectPath,
    /// One more with each asking, so that what is said can be told to
    /// be of this one.
    pub serial: u64,
    pub playing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<Asked>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heard: Option<Heard>,
    /// One more with each asking to time the round trip.
    #[serde(default, skip_serializing_if = "is_none")]
    pub latency: u64,
    /// Whether what goes in and comes out is being kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recording: bool,
    /// One more with each asking to write what was kept, and the name
    /// asked for it.
    #[serde(default, skip_serializing_if = "is_none")]
    pub keep: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_as: Option<String>,
    /// What came of the last of those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<Kept>,
}

impl LiveOp {
    /// Why it cannot be done to what is played now.
    pub fn problem(&self, before: Option<&LiveState>) -> Option<String> {
        let playing = before.is_some_and(|state| state.playing);
        let recording = before.is_some_and(|state| state.recording);
        match self {
            Self::Start(asked) => asked.problem(),
            Self::Stop => None,
            Self::Latency if !playing => Some(
                "nothing is played live: a round trip is timed of what plays (`daudio live \
                 start --input`)"
                    .to_owned(),
            ),
            Self::Latency
                if before
                    .and_then(|state| state.asked.as_ref())
                    .is_none_or(|asked| asked.input.is_none()) =>
            {
                Some(
                    "what plays has no sound input, and a round trip ends in one: start with \
                     an input (`daudio live start --input`)"
                        .to_owned(),
                )
            }
            Self::Latency if recording => {
                Some("it is recording: the probe would be in it. Keep it first".to_owned())
            }
            Self::Record if !playing => {
                Some("nothing is played live: there is nothing to record".to_owned())
            }
            Self::Record if recording => Some("it is recording already".to_owned()),
            Self::Keep { .. } if !recording => {
                Some("nothing is being recorded (`daudio live record` starts)".to_owned())
            }
            Self::Keep { name: Some(name) } if !clip_name(name) => Some(format!(
                "`{name}` is not a name for clips: letters, digits, `-` and `_`, 40 at most"
            )),
            _ => None,
        }
    }
}

/// Whether clips may be named after it.
pub fn clip_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl LiveState {
    /// The state after a change.
    pub fn changed_by(project: &ProjectPath, before: Option<&Self>, op: &LiveOp) -> Self {
        let serial = before.map_or(0, |state| state.serial) + 1;
        match op {
            LiveOp::Start(asked) => Self {
                project: project.clone(),
                serial,
                playing: true,
                asked: Some(asked.clone()),
                heard: None,
                latency: 0,
                recording: false,
                keep: 0,
                keep_as: None,
                kept: None,
            },
            // What was being recorded goes with the playing: it is
            // kept before it is stopped, or not at all.
            LiveOp::Stop => Self {
                project: project.clone(),
                serial,
                playing: false,
                asked: before.and_then(|state| state.asked.clone()),
                heard: None,
                latency: 0,
                recording: false,
                keep: 0,
                keep_as: None,
                kept: before.and_then(|state| state.kept.clone()),
            },
            // The same playing goes on: its serial is the same.
            LiveOp::Latency | LiveOp::Record | LiveOp::Keep { .. } => {
                let mut next = before.cloned().unwrap_or(Self {
                    project: project.clone(),
                    serial,
                    playing: false,
                    asked: None,
                    heard: None,
                    latency: 0,
                    recording: false,
                    keep: 0,
                    keep_as: None,
                    kept: None,
                });
                match op {
                    LiveOp::Latency => next.latency += 1,
                    LiveOp::Record => next.recording = true,
                    LiveOp::Keep { name } => {
                        next.recording = false;
                        next.keep += 1;
                        next.keep_as.clone_from(name);
                        next.kept = None;
                    }
                    _ => {}
                }
                next
            }
        }
    }

    /// What is said of it is kept if it is of this asking.
    pub fn hear(&mut self, said: Heard) -> bool {
        if said.serial != self.serial || !self.playing {
            return false;
        }
        self.heard = Some(said);
        true
    }
}

#[cfg(test)]
mod tests {
    /// Live play takes any rate from the least a sound card usually
    /// gives, and says of another why not, with the nearest. It
    /// took a list of six, and an interface at 352.8 kHz or a rate
    /// between two of the list was refused with the list.
    #[test]
    fn any_rate_above_the_band_is_taken_and_another_is_refused_with_the_nearest() {
        for rate in [
            44_100.0, 45_000.0, 47_952.0, 48_000.0, 50_000.0, 64_000.0, 88_200.0, 96_000.0,
            176_400.0, 192_000.0, 352_800.0, 384_000.0, 768_000.0,
        ] {
            assert_eq!(super::rate_problem(rate), None, "{rate}");
        }
        assert_eq!(
            super::rate_problem(32_000.0).unwrap(),
            "live play does not take 32000 samples a second: it takes any rate from 44100 to \
             768000, since a model is held to ngspice up to 20000 Hz and half the rate must be \
             far enough above that, and both ends are limits of ours; the nearest it takes is \
             44100"
        );
        for rate in [0.0, -48_000.0, 8_000.0, 22_050.0, 40_000.0, 44_099.0] {
            assert!(
                super::rate_problem(rate)
                    .unwrap()
                    .ends_with("the nearest it takes is 44100"),
                "{rate}"
            );
        }
        assert!(
            super::rate_problem(1_536_000.0)
                .unwrap()
                .ends_with("the nearest it takes is 768000")
        );
        assert!(
            super::rate_problem(f64::NAN)
                .unwrap()
                .starts_with("live play does not take a rate that is no number")
        );
    }

    /// The native engine plays at the sound output's own rate where
    /// live play takes it. It knew four rates: an output running at
    /// 192 kHz was asked for 48 kHz, and one that gives no 48 kHz was
    /// refused whatever else it gives.
    #[test]
    fn a_sound_output_is_played_at_its_own_rate_or_the_nearest_it_gives() {
        let of = super::rate_of_output;
        // Its own, usual or not.
        assert_eq!(of(192_000, &[(44_100, 192_000)]), Ok(192_000));
        assert_eq!(
            of(176_400, &[(44_100, 44_100), (176_400, 176_400)]),
            Ok(176_400)
        );
        assert_eq!(of(50_000, &[(50_000, 50_000)]), Ok(50_000));
        assert_eq!(of(352_800, &[(44_100, 384_000)]), Ok(352_800));
        // Not its own: the nearest usual rate it gives.
        assert_eq!(
            of(32_000, &[(32_000, 32_000), (48_000, 48_000)]),
            Ok(48_000)
        );
        assert_eq!(of(22_050, &[(8_000, 96_000)]), Ok(44_100));
        // None usual: the least of what it gives that is taken.
        assert_eq!(
            of(16_000, &[(16_000, 16_000), (60_000, 70_000)]),
            Ok(60_000)
        );
        assert_eq!(of(16_000, &[(8_000, 46_000)]), Ok(44_100));
        // And an output that gives nothing live play takes says what it
        // gives, and why that is not taken.
        let refused = of(16_000, &[(8_000, 8_000), (16_000, 32_000)]).unwrap_err();
        assert!(
            refused.starts_with(
                "the sound output runs at 16000 samples a second and gives 8000, 16000 to \
                 32000 in floating point; live play does not take 16000 samples a second"
            ) && refused.ends_with("the nearest it takes is 44100"),
            "{refused}"
        );
    }

    use super::*;

    #[test]
    fn a_model_steps_one_two_four_eight_or_sixteen_times_a_sample() {
        let asked = |over: usize| -> Asked {
            serde_json::from_value(serde_json::json!({
                "signal": {"kind": "generator", "wave": "sine", "frequency": "1kHz"},
                "over": over,
            }))
            .unwrap()
        };
        for over in OVER {
            assert_eq!(asked(over).problem(), None);
        }
        assert_eq!(
            asked(3).problem().as_deref(),
            Some("a model steps 1, 2, 4, 8 or 16 times a sample, not 3")
        );
    }

    /// What is heard is said to be in time, with how much later than
    /// the model made it; to be catching up, with what is heard
    /// meanwhile; or not to be played at all. Never to be playing where
    /// it is not.
    #[test]
    fn whether_what_is_heard_is_in_time_is_said() {
        let heard = |state: &str| Heard {
            serial: 1,
            state: state.to_owned(),
            engine: "native".to_owned(),
            rate: 48_000.0,
            block: 128,
            mean: 1700.0,
            worst: 2900.0,
            ..Heard::default()
        };
        // Played in the output's own callback: a block over is late.
        let direct = Heard {
            engine: "wasm".to_owned(),
            overruns: 2,
            ..heard("playing")
        };
        assert_eq!(direct.in_time(), "2 overruns");
        // Made ahead: what waits, and how often too little did.
        let ahead = Heard {
            ahead: Some(0.0107),
            overruns: 3,
            ..heard("playing")
        };
        assert_eq!(
            ahead.in_time(),
            "in time, 10.7 ms after the model made it; no gaps; 3 blocks took longer than they \
             last, which is what the wait is for"
        );
        assert!(ahead.told().starts_with(
            "playing at 48000 Hz by native: a block of 128 samples takes 1700.0 us of the 2667 \
             us it lasts (63.75 %), the longest 2900 us; in time, 10.7 ms after the model made \
             it; no gaps"
        ));
        let dry = Heard {
            gaps: 1,
            ..ahead.clone()
        };
        assert!(dry.in_time().contains("; 1 gap; "), "{}", dry.in_time());
        // Slower than the sound: the round, and what is heard of it.
        let round = |togo, sounding| Heard {
            mean: 7000.0,
            round: Some(Round {
                length: 2.0,
                takes: 5.25,
                togo,
                sounding,
                ..Round::default()
            }),
            ..heard(if togo.is_some() {
                "catching up"
            } else {
                "playing"
            })
        };
        assert!(round(Some(5.0), false).told().starts_with(
            "catching up at 48000 Hz by native: a block of 128 samples takes 7000.0 us"
        ));
        assert!(round(Some(5.0), false).in_time().ends_with(
            "read behind where they are made; CATCHING UP: nothing is heard yet, and the first \
             sound is in about 5.0 s"
        ));
        assert!(round(Some(0.0604), true).in_time().ends_with(
            "CATCHING UP: what is heard is the knobs as they were, and as they are in about 60 ms"
        ));
        assert!(round(Some(1.5), true).in_time().ends_with(
            "CATCHING UP: what is heard is the knobs as they were, and as they are in about 1.5 s"
        ));
        assert!(round(None, true).in_time().ends_with(
            "what is heard is the knobs as they are, and a knob turned is heard 5.2 s later"
        ));
        // Why it is played so, where whoever plays says what its
        // blocks took: slower where the signal asks the most, or not
        // slower now and not yet taken to keep up; and when its blocks
        // are not timed for a while.
        let measured = |least, most, again| {
            let mut heard = round(None, true);
            let said = heard.round.as_mut().unwrap();
            (said.least, said.most, said.again) = (Some(least), Some(most), again);
            heard.in_time()
        };
        assert!(
            measured(0.881, 1.504, None).starts_with(
                "slower than the sound in places (a second of its blocks takes from 88 % to \
                 150 % of what it lasts, as the signal goes), so the signal's 2.0 s are worked \
                 out ahead and what is heard is read behind where they are made; what is heard"
            ),
            "{}",
            measured(0.881, 1.504, None)
        );
        assert!(
            measured(0.881, 0.962, Some(5.4)).starts_with(
                "taken to be slower than the sound, and not yet to keep up (a second of its \
                 blocks takes from 88 % to 96 % of what it lasts now, and three in a row under \
                 95 % put it in time again), so the signal's 2.0 s are worked out ahead and \
                 what is heard is read behind where they are made; no block is timed now, and \
                 they are timed again in 5 s; what is heard"
            ),
            "{}",
            measured(0.881, 0.962, Some(5.4))
        );
        assert!(
            measured(1.104, 1.221, None).starts_with(
                "slower than the sound (a second of its blocks takes from 110 % to 122 % of \
                 what it lasts), so the signal's 2.0 s are worked out ahead"
            ),
            "{}",
            measured(1.104, 1.221, None)
        );
        assert!(
            measured(1.2, 1.2, None).starts_with(
                "slower than the sound (a second of its blocks takes 120 % of what it lasts), so"
            ),
            "{}",
            measured(1.2, 1.2, None)
        );
        // A sound input through it: nothing, and the figure.
        let cannot = Heard {
            mean: 3687.0,
            ..heard("cannot keep up")
        };
        assert!(
            cannot.told().starts_with(
                "cannot keep up at 48000 Hz by native: a block of 128 samples takes 3687.0 us of \
                 the 2667 us it lasts (138.26 %), the longest 2900 us; it CANNOT KEEP UP, and \
                 nothing is played"
            ),
            "{}",
            cannot.told()
        );
    }

    #[test]
    fn an_asking_is_numbered_and_what_is_said_of_another_is_not_kept() {
        let project = ProjectPath::root();
        let start: LiveOp = serde_json::from_str(
            r#"{"op":"start","signal":{"kind":"generator","wave":"sine","frequency":"1kHz"}}"#,
        )
        .unwrap();
        let mut state = LiveState::changed_by(&project, None, &start);
        assert!(state.playing && state.serial == 1);
        let said = |serial| Heard {
            serial,
            state: "playing".to_owned(),
            engine: "wasm".to_owned(),
            device: None,
            rate: 48_000.0,
            block: 128,
            mean: 3.1,
            worst: 40.0,
            overruns: 0,
            clipped: 0,
            before: Some(2.9),
            coarse: false,
            over: 0,
            solver: None,
            most: 0,
            held: 0,
            said: None,
            ..Heard::default()
        };
        assert!(!state.hear(said(7)));
        assert!(state.hear(said(1)));
        // 128 samples at 48 kHz last 2667 microseconds.
        let heard = state.heard.clone().unwrap();
        assert!((heard.budget() - 2666.67).abs() < 0.01);
        assert_eq!(
            heard.told(),
            "playing at 48000 Hz by wasm: a block of 128 samples takes 3.1 us of the 2667 us it \
             lasts (0.12 %), the longest 40 us; no overruns; 2.9 us before it started"
        );
        let mut coarse = said(1);
        coarse.coarse = true;
        assert_eq!(
            coarse.told(),
            "playing at 48000 Hz by wasm: a block of 128 samples takes about 3.1 us of the 2667 \
             us it lasts (0.12 %), the mean of all its blocks by a clock of milliseconds; no \
             overruns; 2.9 us before it started"
        );
        // A model with devices says how often it steps and what its
        // solver takes.
        let mut solving = said(1);
        (solving.over, solving.solver, solving.most, solving.held) = (4, Some(1.234), 6, 1);
        assert_eq!(
            solving.told(),
            "playing at 48000 Hz by wasm: a block of 128 samples takes 3.1 us of the 2667 us it \
             lasts (0.12 %), the longest 40 us; no overruns; 2.9 us before it started; the \
             model steps 4 times a sample; the devices' equations take 1.23 steps of the solver \
             for a step of the model, 6 at most, 1 of them WITHOUT AN ANSWER, which kept the \
             last: what is heard there is not the circuit"
        );
        let mut waiting = said(1);
        waiting.state = "waiting for a click".to_owned();
        assert_eq!(
            waiting.told(),
            "waiting for a click at 48000 Hz by wasm; a block of 128 samples took 2.9 us before \
             sound started"
        );
        let stopped = LiveState::changed_by(&project, Some(&state), &LiveOp::Stop);
        assert!(!stopped.playing && stopped.serial == 2 && stopped.asked.is_some());
        let mut stopped = stopped;
        assert!(!stopped.hear(said(2)));
    }

    fn input(more: serde_json::Value) -> Asked {
        serde_json::from_value(serde_json::json!({ "input": more })).unwrap()
    }

    #[test]
    fn an_input_goes_in_in_a_signals_place_and_not_beside_one() {
        assert_eq!(input(serde_json::json!({})).problem(), None);
        assert_eq!(input(serde_json::json!({})).said(), "the sound input");
        let asked = input(serde_json::json!({ "full_scale": "1.5V", "channel": 2 }));
        assert_eq!(asked.said(), "the sound input, channel 2, full scale 1.5V");
        let neither: Asked = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(
            neither
                .problem()
                .unwrap()
                .contains("nothing is said to go in")
        );
        let both: Asked = serde_json::from_value(serde_json::json!({
            "signal": {"kind": "generator", "wave": "sine", "frequency": "1kHz"},
            "input": {},
        }))
        .unwrap();
        assert!(both.problem().unwrap().contains("are both said"));
        let mut timed = input(serde_json::json!({}));
        timed.time = Some(Amount("2s".to_owned()));
        assert!(timed.problem().unwrap().contains("it has no `time`"));
        assert!(
            input(serde_json::json!({ "channel": 0 }))
                .problem()
                .unwrap()
                .contains("counted from 1")
        );
        // What an input does not have is refused, not ignored.
        assert!(
            serde_json::from_value::<Asked>(serde_json::json!({ "input": { "gain": 2 } })).is_err()
        );
    }

    #[test]
    fn what_goes_on_is_timed_recorded_and_kept_without_starting_again() {
        let project = ProjectPath::root();
        let start = LiveOp::Start(input(serde_json::json!({})));
        // Nothing plays: nothing to time, record or keep.
        assert!(
            LiveOp::Latency
                .problem(None)
                .unwrap()
                .contains("nothing is played live")
        );
        assert!(
            LiveOp::Record
                .problem(None)
                .unwrap()
                .contains("nothing to record")
        );
        let keep = LiveOp::Keep { name: None };
        assert!(
            keep.problem(None)
                .unwrap()
                .contains("nothing is being recorded")
        );

        let playing = LiveState::changed_by(&project, None, &start);
        assert_eq!(LiveOp::Latency.problem(Some(&playing)), None);
        let timed = LiveState::changed_by(&project, Some(&playing), &LiveOp::Latency);
        assert_eq!(
            (timed.serial, timed.latency, timed.playing),
            (playing.serial, 1, true)
        );
        let recording = LiveState::changed_by(&project, Some(&timed), &LiveOp::Record);
        assert!(recording.recording && recording.serial == playing.serial);
        assert!(
            LiveOp::Record
                .problem(Some(&recording))
                .unwrap()
                .contains("already")
        );
        assert!(
            LiveOp::Latency
                .problem(Some(&recording))
                .unwrap()
                .contains("the probe would be in it")
        );
        let named = LiveOp::Keep {
            name: Some("../x".to_owned()),
        };
        assert!(
            named
                .problem(Some(&recording))
                .unwrap()
                .contains("not a name for clips")
        );
        let named = LiveOp::Keep {
            name: Some("riff_2".to_owned()),
        };
        assert_eq!(named.problem(Some(&recording)), None);
        let kept = LiveState::changed_by(&project, Some(&recording), &named);
        assert!(!kept.recording && kept.keep == 1 && kept.kept.is_none());
        assert_eq!(kept.keep_as.as_deref(), Some("riff_2"));
        // A signal that goes round has no input for a round trip.
        let round: Asked = serde_json::from_value(serde_json::json!({
            "signal": {"kind": "generator", "wave": "sine", "frequency": "1kHz"},
        }))
        .unwrap();
        let round = LiveState::changed_by(&project, None, &LiveOp::Start(round));
        assert!(
            LiveOp::Latency
                .problem(Some(&round))
                .unwrap()
                .contains("has no sound input")
        );
        // Stopped, what was being recorded goes with it.
        let stopped = LiveState::changed_by(&project, Some(&recording), &LiveOp::Stop);
        assert!(!stopped.recording && !stopped.playing);
    }

    #[test]
    fn the_two_ends_are_said_in_words() {
        let mut heard = Heard {
            state: "playing".to_owned(),
            engine: "native".to_owned(),
            rate: 48_000.0,
            block: 128,
            input: Some("an interface, channel 1".to_owned()),
            in_peak: Some(0.1),
            out_peak: Some(0.5),
            ..Heard::default()
        };
        assert_eq!(
            heard.levels().unwrap(),
            "in -20.0 dBFS peak from an interface, channel 1, out -6.0 dBFS peak"
        );
        heard.in_clipped = 12;
        heard.slips = 2;
        heard.in_peak = Some(0.0);
        let said = heard.levels().unwrap();
        assert!(said.starts_with("in silence peak from an interface, channel 1, THE INPUT CLIPPED (12 samples at full scale)"), "{said}");
        assert!(
            said.ends_with(", 2 blocks for which the input was not in step"),
            "{said}"
        );
        // A round trip, with what the model adds; one that was not
        // found; and one that could not be tried.
        heard.delay = 37;
        heard.trip = Some(Trip {
            of: 1,
            samples: Some(672),
            stands: 40.0,
            agrees: 0.99,
            said: None,
        });
        assert_eq!(
            heard.round_trip().unwrap(),
            "round trip 14.00 ms (672 samples), measured out of the sound output and back in; \
             the model adds 0.77 ms (37 samples)"
        );
        heard.trip = Some(Trip {
            of: 2,
            samples: None,
            stands: 3.1,
            agrees: 0.04,
            said: None,
        });
        let none = heard.round_trip().unwrap();
        assert!(
            none.starts_with("no round trip was measured: the probe did not come back clearly")
        );
        assert!(
            none.contains("0.04 of 1") && none.contains("stood 3.1"),
            "{none}"
        );
        heard.trip.as_mut().unwrap().said = Some("the input is silent".to_owned());
        assert_eq!(
            heard.round_trip().unwrap(),
            "no round trip was measured: the input is silent"
        );
        // What a browser says of itself is said as that.
        heard.claimed = Some(Claimed {
            base: Some(0.0058),
            output: Some(0.066),
            input: None,
        });
        assert_eq!(
            heard.claims().unwrap(),
            "the browser says of its delays, unmeasured: 5.8 ms its own, 66.0 ms the output's"
        );
        assert!(heard.told().contains("round trip") && heard.told().contains("the browser says"));
        assert_eq!(dbfs(1.0), "0.0 dBFS");
    }
}
