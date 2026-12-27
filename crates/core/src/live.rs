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

/// What goes into the circuit: a signal as an analysis writes it (the
/// generator's, a sound of the library, a clip), gone round for as long
/// as it plays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    pub signal: Signal,
    /// How much of it is gone round; all of a sound, and what the
    /// generator makes for a render, if it is not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<Amount>,
    /// What plays it: `wasm`, the analysis pane, if it is not said; or
    /// `native`, a process of the backend's through this computer's
    /// sound output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    /// How many times a sample the model steps: 1, 2, 4 or 8. What is
    /// advised for the circuit, if it is not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<usize>,
}

/// How many times a sample a model may step.
pub const OVER: [usize; 4] = [1, 2, 4, 8];

/// The engines there are.
pub const ENGINES: [&str; 2] = ["wasm", "native"];

impl Asked {
    pub fn native(&self) -> bool {
        self.engine.as_deref() == Some("native")
    }

    /// What is wrong with it, apart from its signal.
    pub fn problem(&self) -> Option<String> {
        match self.engine.as_deref() {
            Some(engine) if !ENGINES.contains(&engine) => Some(format!(
                "the engine is {engine}, and there are {}",
                ENGINES.join(" and ")
            )),
            _ => match self.over {
                Some(over) if !OVER.contains(&over) => Some(format!(
                    "a model steps 1, 2, 4 or 8 times a sample, not {over}"
                )),
                _ => None,
            },
        }
    }

    /// `sine 1kHz -10dBV`, `the sound test-tone`, `the clip riff.wav`.
    pub fn said(&self) -> String {
        let signal = match &self.signal {
            Signal::Generator(generated) => generated.said(),
            Signal::Sound { name, .. } => format!("the sound {name}"),
            Signal::Clip { file, .. } => format!("the clip {file}"),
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
pub enum LiveOp {
    Start(Asked),
    Stop,
}

/// What a pane says of what it plays, a few times a second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Heard {
    /// Which asking it is of.
    pub serial: u64,
    /// `loading`, `playing`, `waiting for a click`, `failed`.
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
        if self.state != "playing" {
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
        let overruns = match self.overruns {
            0 => "no overruns".to_owned(),
            1 => "1 overrun".to_owned(),
            n => format!("{n} overruns"),
        };
        let share = 100.0 * self.mean / budget.max(1e-9);
        let mut told = if self.coarse {
            // A clock of milliseconds cannot time one block: the mean
            // is the share of blocks a step of it fell in.
            format!(
                "{} at {} Hz by {by}: a block of {} samples takes about {:.1} us of the {budget:.0} \
                 us it lasts ({share:.2} %), the mean of all its blocks by a clock of \
                 milliseconds; {overruns}",
                self.state, self.rate, self.block, self.mean,
            )
        } else {
            format!(
                "{} at {} Hz by {by}: a block of {} samples takes {:.1} us of the {budget:.0} us it \
                 lasts ({share:.2} %), the longest {:.0} us; {overruns}",
                self.state, self.rate, self.block, self.mean, self.worst,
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
                1 => "1 of them without an answer, which kept the last".to_owned(),
                n => format!("{n} of them without an answer, which kept the last"),
            };
            told.push_str(&format!(
                "; the devices' equations take {solver:.2} steps of the solver for a step of the \
                 model, {} at most, {held}",
                self.most
            ));
        }
        if self.clipped > 0 {
            told.push_str(&format!("; {} samples held to full scale", self.clipped));
        }
        if let Some(said) = &self.said {
            told.push_str(&format!("; {said}"));
        }
        told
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
            },
            LiveOp::Stop => Self {
                project: project.clone(),
                serial,
                playing: false,
                asked: before.and_then(|state| state.asked.clone()),
                heard: None,
            },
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
    use super::*;

    #[test]
    fn a_model_steps_one_two_four_or_eight_times_a_sample() {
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
            Some("a model steps 1, 2, 4 or 8 times a sample, not 3")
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
             for a step of the model, 6 at most, 1 of them without an answer, which kept the \
             last"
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
}
