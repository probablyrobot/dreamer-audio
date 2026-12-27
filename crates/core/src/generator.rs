//! The signal generator's settings: a waveform, how large, and what is
//! done to the whole of it. As they are written in an analysis; the
//! samples are made by `daudio-dsp` from what these say.
//!
//! No I/O, and no arithmetic on signals: only what the words mean.

use serde::{Deserialize, Serialize};

use crate::analysis::Amount;
use crate::circuit::{Unit, parse_quantity};

/// One of several sines: its frequency, and its level in decibels
/// against the others (0 if not said).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToneSetting {
    pub frequency: Amount,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
}

/// What the generator is set to. `wave` says which waveform; the other
/// settings are the ones that waveform has (see [`WAVES`]), and one that
/// it has not is a mistake, not ignored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Generated {
    pub wave: String,
    /// How large: `100mV` (peak), `1Vrms`, `-10dBV`, `+4dBu`, `-6dBFS`.
    /// 100 mV peak if not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency: Option<Amount>,
    /// A note in place of a frequency: `A4` is 440 Hz, `E2` a guitar's
    /// lowest string, `C#3`, `Bb2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The part of each cycle a square is high, from 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duty: Option<f64>,
    /// How long a pulse is high, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Amount>,
    /// Which noise, or which pluck: the same seed gives the same samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// The sines of a multitone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tones: Option<Vec<ToneSetting>>,
    /// A usual set of them in place of `tones`: `octaves` (31.5 Hz to
    /// 16 kHz) or `thirds` (the third-octave centres from 25 Hz to
    /// 20 kHz).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Amount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<Amount>,
    /// A sweep with an equal time in each hertz, not in each octave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linear: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycles: Option<f64>,
    /// How many cycles a burst takes to come in, and to go out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<f64>,
    /// When an impulse or a step is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Amount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rise: Option<Amount>,
    /// Where along the string the pickup is: 0 at the bridge, 0.5 in the
    /// middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
    /// How long a string takes to fall to a thousandth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decay: Option<Amount>,
    /// The chord a strum plays: one of [`CHORDS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chord: Option<String>,
    /// The time between one string of a strum and the next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apart: Option<Amount>,
    /// A steady voltage added to all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Amount>,
    /// Where in its cycle a periodic waveform starts, in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_in: Option<Amount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_out: Option<Amount>,
    /// The voltage `dBFS` is against; 1 V if not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_scale: Option<Amount>,
}

/// A waveform: its name, what it is, and the settings it has beside the
/// ones every waveform has.
pub struct WaveKind {
    pub name: &'static str,
    pub about: &'static str,
    pub settings: &'static [&'static str],
    /// The settings a signal of it starts with, as they are written:
    /// with these and nothing else it is a signal that runs, so a
    /// waveform chosen by a press is never one that is refused.
    pub starts: &'static str,
}

/// The lowest frequency a waveform with edges is made at, in hertz.
pub const LOWEST_WITH_EDGES: f64 = 10.0;

/// The settings every waveform has.
pub const ALWAYS: [&str; 5] = ["level", "offset", "fade_in", "fade_out", "full_scale"];

pub const WAVES: [WaveKind; 16] = [
    WaveKind {
        name: "sine",
        about: "a sine",
        settings: &["frequency", "note", "phase"],
        starts: r#"{"frequency":"1kHz"}"#,
    },
    WaveKind {
        name: "square",
        about: "a square, high for `duty` of each cycle (a half)",
        settings: &["frequency", "note", "duty", "phase"],
        starts: r#"{"frequency":"1kHz","duty":0.5}"#,
    },
    WaveKind {
        name: "triangle",
        about: "a triangle",
        settings: &["frequency", "note", "phase"],
        starts: r#"{"frequency":"1kHz"}"#,
    },
    WaveKind {
        name: "sawtooth",
        about: "a sawtooth, rising",
        settings: &["frequency", "note", "phase"],
        starts: r#"{"frequency":"1kHz"}"#,
    },
    WaveKind {
        name: "pulse",
        about: "a pulse, high for `width` seconds of each cycle",
        settings: &["frequency", "note", "width", "phase"],
        starts: r#"{"frequency":"1kHz","width":"100us"}"#,
    },
    WaveKind {
        name: "white",
        about: "white noise; its level is its root mean square",
        settings: &["seed"],
        starts: r#"{"seed":1}"#,
    },
    WaveKind {
        name: "pink",
        about: "pink noise, as much in each octave; its level is its root mean square",
        settings: &["seed"],
        starts: r#"{"seed":1}"#,
    },
    WaveKind {
        name: "multitone",
        about: "sines together: `tones`, or a usual `set` (`octaves`, `thirds`)",
        settings: &["tones", "set"],
        starts: r#"{"set":"octaves"}"#,
    },
    WaveKind {
        name: "smpte",
        about: "60 Hz and 7 kHz, four to one: intermodulation as SMPTE measures it",
        settings: &[],
        starts: r#"{}"#,
    },
    WaveKind {
        name: "ccif",
        about: "19 kHz and 20 kHz, equal: intermodulation by the difference tone at 1 kHz",
        settings: &[],
        starts: r#"{}"#,
    },
    WaveKind {
        name: "sweep",
        about: "a sine rising from `start` to `stop` (20 Hz to 20 kHz) over the run, an equal \
                time in each octave, or with `linear` in each hertz: the response from one run",
        settings: &["start", "stop", "linear"],
        starts: r#"{"start":"20Hz","stop":"20kHz"}"#,
    },
    WaveKind {
        name: "burst",
        about: "`cycles` of a sine and then silence, coming in and going out over `edge` cycles",
        settings: &["frequency", "note", "cycles", "edge", "phase"],
        starts: r#"{"frequency":"1kHz","cycles":10,"edge":2}"#,
    },
    WaveKind {
        name: "impulse",
        about: "one sample of the level at `at`",
        settings: &["at"],
        starts: r#"{"at":"1ms"}"#,
    },
    WaveKind {
        name: "step",
        about: "from nothing to the level at `at`, over `rise`",
        settings: &["at", "rise"],
        starts: r#"{"at":"1ms","rise":"0"}"#,
    },
    WaveKind {
        name: "pluck",
        about: "a plucked string at a note, heard by a pickup at `position` along it (0 at \
                the bridge to 0.5), dying away over `decay`; its level is its largest sample",
        settings: &["frequency", "note", "position", "decay", "seed"],
        starts: r#"{"note":"E2","position":0.15,"decay":"2s"}"#,
    },
    WaveKind {
        name: "strum",
        about: "the strings of a guitar `chord` plucked `apart` seconds one after another",
        settings: &["chord", "apart", "position", "decay", "seed"],
        starts: r#"{"chord":"E","apart":"30ms","position":0.15,"decay":"2s"}"#,
    },
];

/// The chords a strum can play, as the notes of a guitar's strings from
/// the lowest that sounds.
pub const CHORDS: [(&str, &[&str]); 8] = [
    ("E", &["E2", "B2", "E3", "G#3", "B3", "E4"]),
    ("Em", &["E2", "B2", "E3", "G3", "B3", "E4"]),
    ("A", &["A2", "E3", "A3", "C#4", "E4"]),
    ("Am", &["A2", "E3", "A3", "C4", "E4"]),
    ("D", &["D3", "A3", "D4", "F#4"]),
    ("Dm", &["D3", "A3", "D4", "F4"]),
    ("G", &["G2", "B2", "D3", "G3", "B3", "G4"]),
    ("C", &["C3", "E3", "G3", "C4", "E4"]),
];

/// Settings to start from: a name, what it is for, and the signal as it
/// is written.
pub const PRESETS: [(&str, &str, &str); 9] = [
    (
        "1 kHz at -10 dBV",
        "the usual line-level tone",
        r#"{"kind": "generator", "wave": "sine", "frequency": "1kHz", "level": "-10dBV"}"#,
    ),
    (
        "guitar level",
        "a sine of 100 mV peak, about what a pickup gives",
        r#"{"kind": "generator", "wave": "sine", "frequency": "1kHz", "level": "100mV"}"#,
    ),
    (
        "SMPTE intermodulation",
        "60 Hz and 7 kHz, four to one",
        r#"{"kind": "generator", "wave": "smpte", "level": "100mV"}"#,
    ),
    (
        "CCIF intermodulation",
        "19 kHz and 20 kHz",
        r#"{"kind": "generator", "wave": "ccif", "level": "100mV"}"#,
    ),
    (
        "sweep 20 Hz to 20 kHz",
        "the response from one run",
        r#"{"kind": "generator", "wave": "sweep", "start": "20Hz", "stop": "20kHz", "level": "100mV"}"#,
    ),
    (
        "square 1 kHz",
        "edges, for ringing and slew",
        r#"{"kind": "generator", "wave": "square", "frequency": "1kHz", "level": "100mV"}"#,
    ),
    (
        "pink noise",
        "as much in each octave, 100 mV rms",
        r#"{"kind": "generator", "wave": "pink", "level": "100mVrms"}"#,
    ),
    (
        "low E string",
        "a plucked string at a guitar's lowest note",
        r#"{"kind": "generator", "wave": "pluck", "note": "E2", "level": "200mV"}"#,
    ),
    (
        "E chord",
        "six strings strummed",
        r#"{"kind": "generator", "wave": "strum", "chord": "E", "level": "300mV"}"#,
    ),
];

/// The generator in words, for a command's help and a tool's: every
/// waveform with its settings, what a level and a note are, and the
/// presets as they are written.
pub fn about() -> String {
    let mut text = String::from(
        "The signal generator is a `signal` of kind `generator` with a `wave`, for a `tran` \
         analysis or a `render`:\n",
    );
    for wave in &WAVES {
        text.push_str(&format!("  {}: {}", wave.name, wave.about));
        if !wave.settings.is_empty() {
            text.push_str(&format!(" ({})", wave.settings.join(", ")));
        }
        text.push('\n');
    }
    text.push_str(&format!(
        "Every one also takes {}. A `level` is a peak (`100mV`), a root mean square (`1Vrms`, \
         `-10dBV`, `+4dBu`) or a peak against `full_scale` (`-6dBFS`, full scale being 1 V if \
         not said); 100 mV peak if not said. A `note` stands for a frequency: `A4` is 440 Hz, \
         `E2` a guitar's lowest string, `C#3`, `Bb2`. `phase` is in degrees. Chords: {}. What \
         a transient run measures goes with the waveform: a sine's harmonics, the \
         intermodulation of `smpte` and `ccif`, the response and the distortion against \
         frequency from a `sweep`, the response from noise and from a multitone.\nPresets:\n",
        ALWAYS.join(", "),
        CHORDS.map(|(name, _)| name).join(", ")
    ));
    for (name, what, written) in PRESETS {
        text.push_str(&format!("  {name} ({what}): {written}\n"));
    }
    text
}

/// How large a signal is, as it was written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Level {
    /// Volts at the peak.
    Peak(f64),
    /// Volts, root mean square.
    Rms(f64),
    /// Its peak against full scale, as a ratio.
    OfFullScale(f64),
}

/// A level as it is written: `100mV` and `0.1` are peaks, `1Vrms` and
/// `250mVrms` root mean squares, `-10dBV` and `+4dBu` root mean squares
/// against 1 V and 0.7746 V, `-6dBFS` a peak against full scale.
pub fn level(text: &str) -> Option<Level> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let decibels = |body: &str| -> Option<f64> {
        let value: f64 = body.strip_prefix('+').unwrap_or(body).parse().ok()?;
        value.is_finite().then(|| 10f64.powf(value / 20.0))
    };
    let lower = text.to_ascii_lowercase();
    if let Some(body) = lower.strip_suffix("dbfs") {
        return decibels(body).map(Level::OfFullScale);
    }
    if let Some(body) = lower.strip_suffix("dbv") {
        return decibels(body).map(Level::Rms);
    }
    if let Some(body) = lower.strip_suffix("dbu") {
        // 0 dBu is the voltage that puts a milliwatt in 600 ohms.
        return decibels(body).map(|ratio| Level::Rms(ratio * 0.6f64.sqrt()));
    }
    if lower.ends_with("rms") {
        let body = &text[..text.len() - 3];
        return parse_quantity(body, Unit::Volt)
            .filter(|volts| *volts >= 0.0)
            .map(Level::Rms);
    }
    parse_quantity(&text, Unit::Volt)
        .filter(|volts| *volts >= 0.0)
        .map(Level::Peak)
}

/// The frequency of a note by its name: a letter, a sharp or a flat if
/// it has one, and its octave. `A4` is 440 Hz.
pub fn note(text: &str) -> Option<f64> {
    let mut letters = text.trim().chars();
    let above_c = match letters.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest: String = letters.collect();
    let (turned, octave) = match rest.strip_prefix('#') {
        Some(octave) => (1, octave),
        None => match rest.strip_prefix('b') {
            Some(octave) => (-1, octave),
            None => (0, rest.as_str()),
        },
    };
    let octave: i32 = octave.parse().ok()?;
    if !(-1..=9).contains(&octave) {
        return None;
    }
    // Semitones from A4, which is the tenth semitone of the fifth octave
    // counted from C-1.
    let semitones = (octave + 1) * 12 + above_c + turned - 69;
    Some(440.0 * 2f64.powf(f64::from(semitones) / 12.0))
}

/// The frequencies of a chord's strings, lowest first.
pub fn chord(name: &str) -> Option<Vec<f64>> {
    CHORDS
        .iter()
        .find(|(chord, _)| *chord == name)
        .map(|(_, notes)| notes.iter().filter_map(|name| note(name)).collect())
}

/// The frequencies of a usual set of tones.
pub fn tone_set(name: &str) -> Option<Vec<f64>> {
    match name {
        "octaves" => Some(vec![
            31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0,
        ]),
        "thirds" => Some(
            // The centres as they are named: 25, 31.5, 40, ... 20 000.
            [
                25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0,
                400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0,
                5000.0, 6300.0, 8000.0, 10_000.0, 12_500.0, 16_000.0, 20_000.0,
            ]
            .to_vec(),
        ),
        _ => None,
    }
}

impl Generated {
    /// The waveform it names, if there is one of that name.
    pub fn kind(&self) -> Option<&'static WaveKind> {
        WAVES.iter().find(|wave| wave.name == self.wave)
    }

    /// The settings that are set, by name.
    fn set(&self) -> Vec<&'static str> {
        [
            ("level", self.level.is_some()),
            ("frequency", self.frequency.is_some()),
            ("note", self.note.is_some()),
            ("duty", self.duty.is_some()),
            ("width", self.width.is_some()),
            ("seed", self.seed.is_some()),
            ("tones", self.tones.is_some()),
            ("set", self.set.is_some()),
            ("start", self.start.is_some()),
            ("stop", self.stop.is_some()),
            ("linear", self.linear.is_some()),
            ("cycles", self.cycles.is_some()),
            ("edge", self.edge.is_some()),
            ("at", self.at.is_some()),
            ("rise", self.rise.is_some()),
            ("position", self.position.is_some()),
            ("decay", self.decay.is_some()),
            ("chord", self.chord.is_some()),
            ("apart", self.apart.is_some()),
            ("offset", self.offset.is_some()),
            ("phase", self.phase.is_some()),
            ("fade_in", self.fade_in.is_some()),
            ("fade_out", self.fade_out.is_some()),
            ("full_scale", self.full_scale.is_some()),
        ]
        .into_iter()
        .filter_map(|(name, is_set)| is_set.then_some(name))
        .collect()
    }

    /// What is wrong with the settings, each as a sentence; `signal.` is
    /// put before each setting's name.
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        let Some(kind) = self.kind() else {
            let names: Vec<&str> = WAVES.iter().map(|wave| wave.name).collect();
            return vec![format!(
                "`signal.wave` is `{}`; it is one of {}",
                self.wave,
                names.join(", ")
            )];
        };
        for name in self.set() {
            if !kind.settings.contains(&name) && !ALWAYS.contains(&name) {
                found.push(format!(
                    "`signal.{name}` is not a setting of a `{}`; it has {}",
                    kind.name,
                    kind.settings
                        .iter()
                        .chain(&ALWAYS)
                        .copied()
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
        let mut quantity = |name: &str, written: &Option<Amount>, unit: Unit, positive: bool| {
            let Some(written) = written else { return };
            match parse_quantity(&written.0, unit) {
                None => found.push(format!(
                    "`signal.{name}` is `{}`, which is not a {}; write it like {}",
                    written.0,
                    unit.quantity(),
                    unit.examples()
                )),
                Some(value) if positive && value <= 0.0 => {
                    found.push(format!("`signal.{name}` must be more than nothing"));
                }
                Some(_) => {}
            }
        };
        quantity("frequency", &self.frequency, Unit::Hertz, true);
        quantity("width", &self.width, Unit::Second, true);
        quantity("start", &self.start, Unit::Hertz, true);
        quantity("stop", &self.stop, Unit::Hertz, true);
        quantity("at", &self.at, Unit::Second, false);
        quantity("rise", &self.rise, Unit::Second, false);
        quantity("decay", &self.decay, Unit::Second, true);
        quantity("apart", &self.apart, Unit::Second, false);
        quantity("offset", &self.offset, Unit::Volt, false);
        quantity("fade_in", &self.fade_in, Unit::Second, false);
        quantity("fade_out", &self.fade_out, Unit::Second, false);
        quantity("full_scale", &self.full_scale, Unit::Volt, true);
        for tone in self.tones.iter().flatten() {
            quantity(
                "tones.frequency",
                &Some(tone.frequency.clone()),
                Unit::Hertz,
                true,
            );
        }
        if let Some(written) = &self.level
            && level(written).is_none()
        {
            found.push(format!(
                "`signal.level` is `{written}`; write a peak (`100mV`), a root mean square \
                 (`1Vrms`, `-10dBV`, `+4dBu`) or a peak against full scale (`-6dBFS`)"
            ));
        }
        if let Some(name) = &self.note {
            if note(name).is_none() {
                found.push(format!(
                    "`signal.note` is `{name}`; a note is a letter, `#` or `b` if it has one, \
                     and its octave: `A4` (440 Hz), `E2`, `C#3`"
                ));
            }
            if self.frequency.is_some() {
                found.push("give `signal.frequency` or `signal.note`, not both".to_owned());
            }
        }
        if self
            .duty
            .is_some_and(|duty| !(0.0..=1.0).contains(&duty) || duty == 0.0)
        {
            found.push("`signal.duty` is from above 0 to 1".to_owned());
        }
        if self.position.is_some_and(|at| !(0.0..=0.5).contains(&at)) {
            found.push(
                "`signal.position` is from 0 (at the bridge) to 0.5 (the middle of the string)"
                    .to_owned(),
            );
        }
        if self.cycles.is_some_and(|cycles| cycles <= 0.0) {
            found.push("`signal.cycles` must be more than nothing".to_owned());
        }
        if self.edge.is_some_and(|edge| edge < 0.0) {
            found.push("`signal.edge` cannot be less than nothing".to_owned());
        }
        // A waveform with edges is the sum of its harmonics up to half
        // the rate: a hundred times more of them at 1 Hz than at 100 Hz,
        // each worked out for every sample.
        if matches!(kind.name, "square" | "triangle" | "sawtooth" | "pulse")
            && let Some(hertz) = self
                .frequency
                .as_ref()
                .and_then(|written| parse_quantity(&written.0, Unit::Hertz))
            && hertz > 0.0
            && hertz < LOWEST_WITH_EDGES
        {
            found.push(format!(
                "`signal.frequency` is under {LOWEST_WITH_EDGES} Hz, the lowest a {} is made at: \
                 it is made of its harmonics, and so low there are too many of them. A sine \
                 goes as low as is wanted",
                kind.name
            ));
        }
        match kind.name {
            "multitone" => match (&self.tones, &self.set) {
                (Some(_), Some(_)) => {
                    found.push("give `signal.tones` or `signal.set`, not both".to_owned());
                }
                (None, None) => found.push(
                    "a multitone needs its `tones` ([{\"frequency\": \"1kHz\"}, ...]) or a \
                     usual `set` (`octaves`, `thirds`)"
                        .to_owned(),
                ),
                (Some(tones), None) if tones.is_empty() => {
                    found.push("`signal.tones` has no tone in it".to_owned());
                }
                (None, Some(set)) if tone_set(set).is_none() => {
                    found.push(format!(
                        "`signal.set` is `{set}`; it is `octaves` or `thirds`"
                    ));
                }
                _ => {}
            },
            "strum" => match &self.chord {
                None => found.push(format!(
                    "a strum needs its `chord`: one of {}",
                    CHORDS.map(|(name, _)| name).join(", ")
                )),
                Some(name) if chord(name).is_none() => found.push(format!(
                    "`signal.chord` is `{name}`; it is one of {}",
                    CHORDS.map(|(name, _)| name).join(", ")
                )),
                Some(_) => {}
            },
            "pulse" if self.width.is_none() => {
                found.push("a pulse needs its `width`, in seconds".to_owned());
            }
            _ => {}
        }
        found
    }

    /// How long a transient run with it is if `time` does not say: long
    /// enough for what is measured from it.
    pub fn seconds(&self) -> f64 {
        match self.wave.as_str() {
            // Whole cycles of 20 Hz, which 60 Hz and 7 kHz have in common.
            "smpte" => 0.3,
            "multitone" | "white" | "pink" => 0.5,
            "sweep" => 1.0,
            "pluck" => 2.0,
            "strum" => 3.0,
            _ => 20e-3,
        }
    }

    /// `sine 1kHz -10dBV`, `smpte 100mV`, `strum E 300mV`.
    pub fn said(&self) -> String {
        let mut said = vec![self.wave.clone()];
        if let Some(frequency) = &self.frequency {
            said.push(frequency.0.clone());
        }
        for word in [&self.note, &self.chord, &self.set].into_iter().flatten() {
            said.push(word.clone());
        }
        if let (Some(start), Some(stop)) = (&self.start, &self.stop) {
            said.push(format!("{} to {}", start.0, stop.0));
        }
        said.push(self.level.clone().unwrap_or_else(|| "100mV".to_owned()));
        said.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_waveform_starts_as_a_signal_that_runs_and_so_does_every_preset() {
        for kind in &WAVES {
            let mut written: serde_json::Value = serde_json::from_str(kind.starts).unwrap();
            // Only settings the waveform has, each shown by the pane.
            for name in written.as_object().unwrap().keys() {
                assert!(
                    kind.settings.contains(&name.as_str()),
                    "{}: {name}",
                    kind.name
                );
            }
            written["wave"] = kind.name.into();
            let signal: Generated = serde_json::from_value(written).unwrap();
            assert_eq!(signal.problems(), Vec::<String>::new(), "{}", kind.name);
        }
        // A square of half a hertz would be a hundred thousand harmonics
        // for every sample: it is refused, and a sine so low is not.
        let of = |written: &str| {
            serde_json::from_str::<Generated>(written)
                .unwrap()
                .problems()
        };
        let refused = of(r#"{"wave":"square","frequency":"0.5"}"#);
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(refused[0].contains("under 10 Hz"), "{refused:?}");
        assert_eq!(
            of(r#"{"wave":"square","frequency":"10Hz"}"#),
            Vec::<String>::new()
        );
        assert_eq!(
            of(r#"{"wave":"sine","frequency":"0.5"}"#),
            Vec::<String>::new()
        );
        for (name, _, written) in PRESETS {
            // A preset is written as an analysis has it, with its kind.
            let mut written: serde_json::Value = serde_json::from_str(written).unwrap();
            written.as_object_mut().unwrap().remove("kind");
            let signal: Generated = serde_json::from_value(written).unwrap();
            assert_eq!(signal.problems(), Vec::<String>::new(), "{name}");
        }
    }

    #[test]
    fn a_level_is_a_peak_a_root_mean_square_or_against_full_scale() {
        assert_eq!(level("100mV"), Some(Level::Peak(0.1)));
        assert_eq!(level("0.25"), Some(Level::Peak(0.25)));
        assert_eq!(level("1 Vrms"), Some(Level::Rms(1.0)));
        assert_eq!(level("250mVrms"), Some(Level::Rms(0.25)));
        assert_eq!(level("0dBV"), Some(Level::Rms(1.0)));
        let near = |found: Option<Level>, wanted: f64| match found {
            Some(Level::Rms(volts) | Level::OfFullScale(volts)) => {
                assert!(
                    (volts - wanted).abs() < 1e-4 * wanted,
                    "{volts} and {wanted}"
                );
            }
            other => panic!("{other:?}"),
        };
        // -10 dBV is 316.2 mV; +4 dBu is 1.228 V; 0 dBu is 774.6 mV.
        near(level("-10dBV"), 0.31623);
        near(level("+4dBu"), 1.2277);
        near(level("0dbu"), 0.77460);
        // -6 dBFS is 0.5012 of full scale.
        near(level("-6dBFS"), 0.50119);
        assert!(matches!(level("-6dBFS"), Some(Level::OfFullScale(_))));
        for not in ["", "loud", "-1V", "dBV", "3 apples", "1kHz"] {
            assert_eq!(level(not), None, "{not}");
        }
    }

    #[test]
    fn a_note_has_its_frequency_and_a_chord_its_strings() {
        let near = |name: &str, wanted: f64| {
            let found = note(name).unwrap_or_else(|| panic!("{name}"));
            assert!((found - wanted).abs() < 0.005, "{name}: {found}");
        };
        // A guitar's open strings, and the A the others are tuned from.
        near("A4", 440.0);
        near("E2", 82.41);
        near("A2", 110.0);
        near("D3", 146.83);
        near("G3", 196.0);
        near("B3", 246.94);
        near("E4", 329.63);
        near("C#4", 277.18);
        near("Bb2", 116.54);
        near("c4", 261.63);
        for not in ["", "H2", "A", "A#", "A44", "4A", "A-3"] {
            assert_eq!(note(not), None, "{not}");
        }
        let e = chord("E").unwrap();
        assert_eq!(e.len(), 6);
        assert!((e[0] - 82.41).abs() < 0.005 && (e[5] - 329.63).abs() < 0.005);
        assert!(e.windows(2).all(|pair| pair[1] > pair[0]));
        assert_eq!(chord("H"), None);
        assert_eq!(tone_set("octaves").unwrap().len(), 10);
        assert_eq!(tone_set("thirds").unwrap().len(), 30);
    }

    #[test]
    fn every_preset_is_a_generator_with_nothing_wrong() {
        for (name, _, written) in PRESETS {
            let value: serde_json::Value = serde_json::from_str(written).unwrap();
            assert_eq!(value["kind"], "generator", "{name}");
            let mut settings = value.clone();
            settings.as_object_mut().unwrap().remove("kind");
            let generated: Generated = serde_json::from_value(settings).unwrap();
            assert_eq!(generated.problems(), Vec::<String>::new(), "{name}");
        }
    }

    #[test]
    fn a_setting_a_waveform_has_not_is_a_mistake() {
        let of = |written: &str| -> Vec<String> {
            serde_json::from_str::<Generated>(written)
                .unwrap()
                .problems()
        };
        assert_eq!(
            of(r#"{"wave": "sine", "frequency": "1kHz", "duty": 0.3}"#),
            [
                "`signal.duty` is not a setting of a `sine`; it has frequency, note, phase, level, \
              offset, fade_in, fade_out, full_scale"
            ]
        );
        assert_eq!(
            of(r#"{"wave": "wobble"}"#),
            [
                "`signal.wave` is `wobble`; it is one of sine, square, triangle, sawtooth, pulse, \
              white, pink, multitone, smpte, ccif, sweep, burst, impulse, step, pluck, strum"
            ]
        );
        assert_eq!(
            of(r#"{"wave": "sine", "frequency": "1kHz", "note": "A4"}"#),
            ["give `signal.frequency` or `signal.note`, not both"]
        );
        assert_eq!(
            of(r#"{"wave": "strum", "chord": "H7"}"#),
            ["`signal.chord` is `H7`; it is one of E, Em, A, Am, D, Dm, G, C"]
        );
        assert_eq!(
            of(r#"{"wave": "multitone"}"#).len(),
            1,
            "a multitone with no tones"
        );
        assert_eq!(
            of(r#"{"wave": "square", "frequency": "fast", "level": "loud"}"#).len(),
            2
        );
        // A setting no waveform has is not read at all.
        assert!(serde_json::from_str::<Generated>(r#"{"wave": "sine", "wobble": 1}"#).is_err());
    }
}
