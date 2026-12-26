//! Playing rendered sound: what there is to hear, what is asked to be
//! played, and what the pane that plays it says of itself.
//!
//! The backend holds what is wanted; the analysis pane plays it and says
//! back what it is doing. Nothing here makes a sound or reads a file.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::ProjectPath;

/// Which of a render's sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Which {
    /// The sound as it went in: the source's own voltage.
    #[serde(rename = "in")]
    Input,
    /// What came out, through the cabinet if the render has one.
    #[serde(rename = "out")]
    Output,
    /// What came out before the cabinet.
    #[serde(rename = "dry")]
    Dry,
}

impl Which {
    pub fn word(self) -> &'static str {
        match self {
            Self::Input => "in",
            Self::Output => "out",
            Self::Dry => "dry",
        }
    }
}

/// One sound of one kept render, as it is named: `7:out`, `7:in`, and
/// `7.2:out` for the second setting of a render made over a sweep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundId {
    /// The kept report's number.
    pub run: u64,
    /// Which setting of a sweep, from 0.
    pub setting: usize,
    pub which: Which,
}

impl fmt::Display for SoundId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.run)?;
        if self.setting > 0 {
            write!(f, ".{}", self.setting + 1)?;
        }
        write!(f, ":{}", self.which.word())
    }
}

impl FromStr for SoundId {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let wrong = || {
            format!(
                "`{text}` is not a sound: one is named like `7:out`, `7:in` or `7.2:out`, as \
                 the list has them"
            )
        };
        let (run, which) = text.split_once(':').unwrap_or((text, "out"));
        let which = match which {
            "in" => Which::Input,
            "out" => Which::Output,
            "dry" => Which::Dry,
            _ => return Err(wrong()),
        };
        let (run, setting) = match run.split_once('.') {
            Some((run, setting)) => (
                run,
                setting
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n >= 1)
                    .ok_or_else(wrong)?
                    - 1,
            ),
            None => (run, 0),
        };
        Ok(Self {
            run: run.parse().map_err(|_| wrong())?,
            setting,
            which,
        })
    }
}

/// One sound there is to hear.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    /// Its name, as `SoundId` writes it.
    pub id: String,
    /// The render's own name.
    pub name: String,
    /// What it is, in words: `out`, `in`, `out before the cabinet`, with
    /// the setting of a sweep it is for.
    pub what: String,
    /// What was played: a clip's file name, or the generator's words.
    pub of: String,
    /// When the render was made, in milliseconds since 1970.
    pub made: u64,
    /// The circuit has changed since.
    pub stale: bool,
    pub rate: u32,
    pub seconds: f64,
    /// The voltage a full-scale sample stands for.
    pub full_scale: f64,
    /// Its largest sample and its root mean square, against full scale.
    pub peak: f64,
    pub rms: f64,
}

/// Which of the two sounds is heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    A,
    B,
}

impl Side {
    pub fn word(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
        }
    }
}

impl FromStr for Side {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "a" | "A" => Ok(Self::A),
            "b" | "B" => Ok(Self::B),
            _ => Err(format!("`{text}` is not a side: `a` or `b`")),
        }
    }
}

/// What to play.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    /// The sound that is A; the newest render's output if not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a: Option<String>,
    /// A second sound, B, played in time with A, to switch to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b: Option<String>,
    /// Which is heard first.
    #[serde(default)]
    pub hear: Side,
    /// Bring the louder of the two down to the quieter's root mean square.
    #[serde(default)]
    pub matched: bool,
    /// The stretch to go round, in seconds from the start; the whole
    /// sound if not said.
    #[serde(default, rename = "loop", skip_serializing_if = "Option::is_none")]
    pub region: Option<(f64, f64)>,
}

/// A change to what is played.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PlayOp {
    /// Play this, from the start, going round until stopped. Asked again
    /// with the same sounds, it goes on from where it is.
    Start(Asked),
    Stop,
    /// Switch to the other sound, in time.
    Hear {
        side: Side,
    },
    /// Go round this stretch; the whole sound with none.
    Loop {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        region: Option<(f64, f64)>,
    },
    Match {
        matched: bool,
    },
}

/// What the pane that plays says of itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Heard {
    /// Which asking it answers: `Playback::serial`.
    pub serial: u64,
    /// `playing`, `waiting` (the page may not make sound until someone
    /// has clicked in it), `stopped` or `failed`.
    pub state: String,
    /// How it plays: `worklet` or `buffer`.
    #[serde(default)]
    pub engine: String,
    /// Where it is in the sound, in seconds.
    #[serde(default)]
    pub position: f64,
    /// Why it failed, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

/// What is being played, as the backend holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Playback {
    pub project: ProjectPath,
    /// Counts every change, so that a pane knows a newer asking from one
    /// it has acted on.
    pub serial: u64,
    /// Counts every start from the beginning.
    pub started: u64,
    pub playing: bool,
    pub a: Sound,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b: Option<Sound>,
    pub hear: Side,
    pub matched: bool,
    /// What each is multiplied by as it is played: 1, or under 1 for the
    /// louder of two that are matched.
    pub gains: (f64, f64),
    #[serde(default, rename = "loop", skip_serializing_if = "Option::is_none")]
    pub region: Option<(f64, f64)>,
    /// What the pane last said, if one has answered this asking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heard: Option<Heard>,
}

/// What two sounds are multiplied by to be equally loud: the louder comes
/// down to the quieter, so that matching never makes anything louder than
/// it was written. A silent one is left alone.
pub fn matched_gains(a: f64, b: f64) -> (f64, f64) {
    if !(a > 0.0 && b > 0.0) {
        return (1.0, 1.0);
    }
    if a > b { (b / a, 1.0) } else { (1.0, a / b) }
}

/// A stretch to go round, if it is one within a sound of `seconds`.
pub fn region_problem(region: (f64, f64), seconds: f64) -> Option<String> {
    let (from, to) = region;
    if !(from.is_finite() && to.is_finite()) || from < 0.0 || to <= from {
        return Some(format!(
            "a loop goes from one time to a later one, in seconds: {from} to {to} is not one"
        ));
    }
    if to > seconds + 1e-9 {
        return Some(format!(
            "the loop ends at {to} s, but the sound is {seconds:.3} s long"
        ));
    }
    if to - from < 0.01 {
        return Some("a loop is at least 10 ms long".to_owned());
    }
    None
}

/// A stretch from text: `0.5..1.2`, in seconds.
pub fn region(text: &str) -> Result<(f64, f64), String> {
    let wrong = || format!("`{text}` is not a stretch: write one like `0.5..1.2`, in seconds");
    let (from, to) = text.split_once("..").ok_or_else(wrong)?;
    let number = |part: &str| {
        part.trim()
            .trim_end_matches('s')
            .trim()
            .parse::<f64>()
            .map_err(|_| wrong())
    };
    Ok((number(from)?, number(to)?))
}

fn decibels(ratio: f64) -> String {
    if ratio > 0.0 {
        format!("{:+.1} dB", 20.0 * ratio.log10())
    } else {
        "silent".to_owned()
    }
}

impl Sound {
    /// One line of the list: `7:out  drive, out: 2.00 s of e-chord, -18.3 dBFS rms, peak -4.1`.
    pub fn said(&self) -> String {
        let level = if self.rms > 0.0 {
            format!(
                "{:.1} dBFS rms, peak {:.1}",
                20.0 * self.rms.log10(),
                20.0 * self.peak.max(f64::MIN_POSITIVE).log10()
            )
        } else {
            "silent".to_owned()
        };
        format!(
            "{}  {}, {}: {:.2} s of {}, {level}{}",
            self.id,
            self.name,
            self.what,
            self.seconds,
            self.of,
            if self.stale {
                "; the circuit has changed since"
            } else {
                ""
            }
        )
    }
}

impl Playback {
    /// The sound that is heard.
    pub fn heard_sound(&self) -> &Sound {
        match (self.hear, &self.b) {
            (Side::B, Some(b)) => b,
            _ => &self.a,
        }
    }

    /// What is being played and whether anything plays it, in lines. It
    /// says what the pane says: nobody here can hear.
    pub fn said(&self) -> Vec<String> {
        let mut lines = self.asked_said();
        lines.extend(self.pane_said());
        lines
    }

    /// What is asked to be played, in lines.
    pub fn asked_said(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let sound = self.heard_sound();
        let which = if self.b.is_some() {
            format!("{}, ", self.hear.word())
        } else {
            String::new()
        };
        lines.push(format!(
            "{}: {which}{} ({}, {})",
            if self.playing { "playing" } else { "stopped" },
            sound.id,
            sound.name,
            sound.what
        ));
        if let Some(b) = &self.b {
            lines.push(format!(
                "A is {} ({}, {}), B is {} ({}, {})",
                self.a.id, self.a.name, self.a.what, b.id, b.name, b.what
            ));
            lines.push(if self.matched {
                format!(
                    "matched in level: A at {}, B at {}",
                    decibels(self.gains.0),
                    decibels(self.gains.1)
                )
            } else {
                format!(
                    "not matched in level: B is {} against A by root mean square",
                    decibels(if self.a.rms > 0.0 {
                        b.rms / self.a.rms
                    } else {
                        0.0
                    })
                )
            });
        }
        lines.push(match self.region {
            Some((from, to)) => format!("going round {from:.3} s to {to:.3} s"),
            None => format!("going round the whole {:.2} s", sound.seconds),
        });
        lines
    }

    /// What the pane that plays says it is doing, while something is to
    /// be played.
    pub fn pane_said(&self) -> Option<String> {
        self.playing.then(|| match &self.heard {
            None => "no pane has said it is playing this: the analysis pane plays sound, \
                         and it must be open"
                .to_owned(),
            Some(heard) => match heard.state.as_str() {
                "playing" => format!(
                    "the analysis pane says it is playing, at {:.2} s ({})",
                    heard.position, heard.engine
                ),
                "waiting" => "the analysis pane is waiting for a click: a page may not \
                                  make sound until someone has clicked in it. Ask the user to \
                                  press Play there"
                    .to_owned(),
                "failed" => format!(
                    "the analysis pane could not play it: {}",
                    heard.said.as_deref().unwrap_or("it did not say why")
                ),
                other => format!("the analysis pane says: {other}"),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_is_named_and_read_back() {
        for (text, run, setting, which) in [
            ("7:out", 7, 0, Which::Output),
            ("7:in", 7, 0, Which::Input),
            ("12.3:dry", 12, 2, Which::Dry),
        ] {
            let id: SoundId = text.parse().unwrap();
            assert_eq!((id.run, id.setting, id.which), (run, setting, which));
            assert_eq!(id.to_string(), text);
        }
        // A number alone is that render's output.
        assert_eq!("7".parse::<SoundId>().unwrap().to_string(), "7:out");
        for wrong in ["", "x:out", "7:loud", "7.0:out", "7.x:in"] {
            let error = wrong.parse::<SoundId>().unwrap_err();
            assert!(error.contains("is not a sound"), "{wrong}: {error}");
        }
    }

    #[test]
    fn matching_brings_the_louder_down_and_never_anything_up() {
        assert_eq!(matched_gains(0.2, 0.1), (0.5, 1.0));
        assert_eq!(matched_gains(0.1, 0.4), (1.0, 0.25));
        assert_eq!(matched_gains(0.3, 0.3), (1.0, 1.0));
        // Silence cannot be matched to.
        assert_eq!(matched_gains(0.0, 0.4), (1.0, 1.0));
    }

    #[test]
    fn a_loop_is_a_stretch_within_the_sound() {
        assert_eq!(region("0.5..1.2").unwrap(), (0.5, 1.2));
        assert_eq!(region("0.5s .. 1.2s").unwrap(), (0.5, 1.2));
        assert!(region("0.5-1.2").unwrap_err().contains("0.5..1.2"));
        assert_eq!(region_problem((0.5, 1.2), 2.0), None);
        assert!(region_problem((1.2, 0.5), 2.0).unwrap().contains("later"));
        assert!(
            region_problem((0.5, 2.5), 2.0)
                .unwrap()
                .contains("2.000 s long")
        );
        assert!(region_problem((0.5, 0.505), 2.0).unwrap().contains("10 ms"));
    }

    #[test]
    fn what_is_played_is_said_with_what_the_pane_says() {
        let sound = |id: &str, what: &str, rms: f64| Sound {
            id: id.to_owned(),
            name: "drive".to_owned(),
            what: what.to_owned(),
            of: "e-chord.wav".to_owned(),
            made: 0,
            stale: false,
            rate: 48_000,
            seconds: 2.0,
            full_scale: 1.0,
            peak: rms * 2.0,
            rms,
        };
        let mut playback = Playback {
            project: "drive".parse().unwrap(),
            serial: 3,
            started: 1,
            playing: true,
            a: sound("7:out", "out", 0.2),
            b: Some(sound("7:in", "in", 0.1)),
            hear: Side::B,
            matched: true,
            gains: matched_gains(0.2, 0.1),
            region: Some((0.5, 1.25)),
            heard: None,
        };
        let lines = playback.said();
        assert_eq!(lines[0], "playing: B, 7:in (drive, in)");
        assert_eq!(lines[2], "matched in level: A at -6.0 dB, B at +0.0 dB");
        assert_eq!(lines[3], "going round 0.500 s to 1.250 s");
        assert!(lines[4].starts_with("no pane has said it is playing this"));
        playback.heard = Some(Heard {
            serial: 3,
            state: "waiting".to_owned(),
            engine: String::new(),
            position: 0.0,
            said: None,
        });
        assert!(playback.said()[4].contains("waiting for a click"));
        playback.heard.as_mut().unwrap().state = "playing".to_owned();
        playback.heard.as_mut().unwrap().engine = "worklet".to_owned();
        playback.heard.as_mut().unwrap().position = 0.75;
        assert_eq!(
            playback.said()[4],
            "the analysis pane says it is playing, at 0.75 s (worklet)"
        );
        assert_eq!(
            playback.a.said(),
            "7:out  drive, out: 2.00 s of e-chord.wav, -14.0 dBFS rms, peak -8.0"
        );
    }
}
