//! The settings of a project's analyses: what `analysis.json` holds.
//!
//! An analysis has a name and a kind, and says only what differs from
//! that kind's usual settings. Quantities are written as on a schematic:
//! `"1kHz"`, `"100mV"`, `"20ms"`; a bare number is in the base unit.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

use crate::circuit::{LOAD_KINDS, SOURCE_KINDS, Setting, Termination, Unit, parse_quantity};
use crate::generator::Generated;

/// The version of the file this build reads and writes.
pub const FORMAT: u32 = 1;

/// A quantity as it was written. A number in the file is read as its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Amount(pub String);

impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Text(String),
            Number(f64),
        }
        Ok(match Written::deserialize(deserializer)? {
            Written::Text(text) => Self(text),
            Written::Number(number) => Self(number.to_string()),
        })
    }
}

impl From<&str> for Amount {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The operating point: every voltage, current and dissipation at rest.
    Op,
    /// Small-signal response over frequency: gain, phase, impedances.
    Ac,
    /// What the circuit does over time with a signal at its input.
    Tran,
    /// The output as a source's direct voltage is swept.
    Dc,
    /// The output against the input over one cycle of a sine: where a
    /// stage clips, also behind coupling capacitors.
    Transfer,
    /// Noise at the output, and referred to the input.
    Noise,
    /// A clip of sound through the circuit, written as sound.
    Render,
    /// What each part dissipates on average with a sine at the input, at
    /// each of a few levels: an output stage is warmest under full power.
    Dissipation,
}

impl Kind {
    pub const ALL: [Self; 8] = [
        Self::Op,
        Self::Ac,
        Self::Tran,
        Self::Dc,
        Self::Transfer,
        Self::Noise,
        Self::Render,
        Self::Dissipation,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Op => "op",
            Self::Ac => "ac",
            Self::Tran => "tran",
            Self::Dc => "dc",
            Self::Transfer => "transfer",
            Self::Noise => "noise",
            Self::Render => "render",
            Self::Dissipation => "dissipation",
        }
    }

    /// What it is, in a few words.
    pub fn phrase(self) -> &'static str {
        match self {
            Self::Op => "operating point",
            Self::Ac => "frequency response",
            Self::Tran => "transient",
            Self::Dc => "DC sweep",
            Self::Transfer => "transfer curve",
            Self::Noise => "noise",
            Self::Render => "rendered audio",
            Self::Dissipation => "dissipation under signal",
        }
    }

    /// The settings that mean something to it, besides those every kind
    /// has.
    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Op => &[],
            Self::Ac => &[
                "input",
                "output",
                "reference",
                "start",
                "stop",
                "points",
                "driver",
                "load",
                "volume",
            ],
            Self::Noise => &[
                "input", "output", "start", "stop", "points", "driver", "load", "volume",
            ],
            Self::Dc => &["source", "output", "start", "stop", "points"],
            Self::Tran => &[
                "input", "output", "signal", "time", "rate", "driver", "load", "volume",
            ],
            Self::Transfer => &["input", "output", "signal", "driver", "load", "volume"],
            Self::Dissipation => &[
                "input", "signal", "levels", "time", "rate", "driver", "load", "volume",
            ],
            Self::Render => &[
                "input",
                "output",
                "signal",
                "time",
                "rate",
                "driver",
                "load",
                "volume",
                "oversample",
                "cabinet",
                "output_full_scale",
            ],
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// What a transient run puts on the input. Amplitudes are peak volts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Signal {
    Sine {
        frequency: Amount,
        amplitude: Amount,
    },
    /// Two sines added, each of this amplitude.
    TwoTone {
        frequencies: [Amount; 2],
        amplitude: Amount,
    },
    /// From one voltage to another.
    Step {
        from: Amount,
        to: Amount,
        /// When; a tenth of the run if not said.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Amount>,
        /// How long the edge takes; 1 µs if not said.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rise: Option<Amount>,
    },
    /// So many cycles of a sine, then silence.
    Burst {
        frequency: Amount,
        amplitude: Amount,
        cycles: u32,
    },
    /// A WAV file in the project's `audio/`.
    Clip {
        file: String,
        /// The voltage a full-scale sample stands for; 1 V if not said.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        full_scale: Option<Amount>,
    },
    /// A sound of the library (`crate::sound`), by its name. Its record
    /// says what full scale stands for and what source to model behind
    /// it, unless `full_scale` here or the analysis's `driver` say other.
    Sound {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        full_scale: Option<Amount>,
    },
    /// What the signal generator is set to (`crate::generator`).
    Generator(Box<Generated>),
}

/// A guitar's volume control: a potentiometer across the pickup, its
/// wiper to the cable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Volume {
    /// The potentiometer's resistance: `500k` with humbuckers, `250k`
    /// with single coils.
    pub pot: Amount,
    /// How much of that resistance lies under the wiper, from 0 (silent)
    /// to 1 (full up). It is the resistance, not the knob's angle: an
    /// audio taper at half way is near 0.1.
    pub at: f64,
}

/// Whether a file's name stays inside the project's `audio/`.
fn in_audio(file: &str) -> bool {
    !file.is_empty()
        && !file.starts_with(['/', '\\'])
        && !file
            .split(['/', '\\'])
            .any(|part| part == ".." || part.is_empty())
}

/// The same analysis at each of several settings of one control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    /// The potentiometer or switch: `RV1`.
    pub control: String,
    /// Rotations from 0 to 1, or switch positions. Without them: `steps`
    /// rotations evenly from 0 to 1, or every position of a switch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<Setting>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<u32>,
}

fn none<T>(value: &Option<T>) -> bool {
    value.is_none()
}

/// One named analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Analysis {
    pub name: String,
    pub kind: Kind,
    /// The input port that is driven; the first if not said.
    #[serde(default, skip_serializing_if = "none")]
    pub input: Option<String>,
    /// What is measured: an output port, a probe or a net; the first
    /// output port if not said.
    #[serde(default, skip_serializing_if = "none")]
    pub output: Option<String>,
    /// What gain is measured from: a probe or a net; the input port's
    /// net if not said.
    #[serde(default, skip_serializing_if = "none")]
    pub reference: Option<String>,
    /// The port a DC sweep sweeps: an input or a supply.
    #[serde(default, skip_serializing_if = "none")]
    pub source: Option<String>,
    /// Where a sweep starts and stops: frequencies, or for a DC sweep
    /// voltages.
    #[serde(default, skip_serializing_if = "none")]
    pub start: Option<Amount>,
    #[serde(default, skip_serializing_if = "none")]
    pub stop: Option<Amount>,
    /// Points in each decade of frequency, or in the whole of a DC sweep.
    #[serde(default, skip_serializing_if = "none")]
    pub points: Option<u32>,
    #[serde(default, skip_serializing_if = "none")]
    pub signal: Option<Signal>,
    /// How long a transient run is.
    #[serde(default, skip_serializing_if = "none")]
    pub time: Option<Amount>,
    /// How many results a second a transient run gives.
    #[serde(default, skip_serializing_if = "none")]
    pub rate: Option<Amount>,
    /// The simulator's relative tolerance, where its usual 0.001 is too
    /// coarse: distortion far below a percent needs 1e-5 or less.
    /// What drives the input for this analysis, in place of the input
    /// port's own source.
    #[serde(default, skip_serializing_if = "none")]
    pub driver: Option<Termination>,
    /// What the output drives for this analysis, in place of the output
    /// port's own load.
    #[serde(default, skip_serializing_if = "none")]
    pub load: Option<Termination>,
    /// A pickup's volume control.
    #[serde(default, skip_serializing_if = "none")]
    pub volume: Option<Volume>,
    /// How many times the rate of the sound a render is simulated at.
    #[serde(default, skip_serializing_if = "none")]
    pub oversample: Option<u32>,
    /// A cabinet's impulse response, a WAV in the project's `audio/`,
    /// applied to a render after the simulation.
    #[serde(default, skip_serializing_if = "none")]
    pub cabinet: Option<String>,
    /// The voltage at the output that a full-scale sample of a render
    /// stands for; the clip's own full scale if not said.
    #[serde(default, skip_serializing_if = "none")]
    pub output_full_scale: Option<Amount>,
    /// The shares of the signal's amplitude a `dissipation` is found at;
    /// 1, 0.8, 0.64, 0.5 and 0.35 if not said.
    #[serde(default, skip_serializing_if = "none")]
    pub levels: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "none")]
    pub reltol: Option<f64>,
    /// The temperature the circuit is at, in degrees Celsius; 27 if
    /// not said, which is where every model's figures are given.
    #[serde(default, skip_serializing_if = "none")]
    pub temperature: Option<f64>,
    /// How long a run may take before it is stopped; a minute if not said.
    #[serde(default, skip_serializing_if = "none")]
    pub limit: Option<Amount>,
    /// Controls held somewhere else than the circuit has them, for this
    /// analysis only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub controls: BTreeMap<String, Setting>,
    #[serde(default, skip_serializing_if = "none")]
    pub sweep: Option<Sweep>,
}

/// A quantity that is set, or `usual`; an error names the setting.
pub fn amount(name: &str, written: Option<&Amount>, unit: Unit, usual: f64) -> Result<f64, String> {
    match written {
        None => Ok(usual),
        Some(written) => parse_quantity(&written.0, unit).ok_or_else(|| {
            format!(
                "`{name}` is `{written}`, which is not a {}; write it like {}",
                unit.quantity(),
                unit.examples()
            )
        }),
    }
}

/// The temperatures an analysis may be run at, in degrees Celsius: what
/// parts are rated for, and a little past.
pub const COLDEST: f64 = -55.0;
pub const HOTTEST: f64 = 150.0;

/// Where every model's figures are given, and where a run is unless its
/// analysis says another temperature, in degrees Celsius.
pub const ROOM: f64 = 27.0;

/// What a run at another temperature is and is not, for its notes.
pub fn temperature_said(degrees: f64) -> String {
    format!(
        "run at {degrees} °C, not the {ROOM} °C every model's figures are given at: each diode, \
         transistor, JFET and MOSFET is at that temperature by its own model's figures (a junction's \
         drop, a leakage, a gain where the model says how it moves), inside an op-amp's model \
         too. Resistors, capacitors, inductors, transformers and potentiometers are what they \
         are at {ROOM} °C, since no part's record says how they move, and a tube's model does \
         not change with it. Every part is taken to be at the one temperature: what a part \
         warms itself by is not in it. Live play is always at {ROOM} °C"
    )
}

impl Analysis {
    /// An analysis of this kind with its usual settings.
    pub fn new(name: &str, kind: Kind) -> Self {
        Self {
            name: name.to_owned(),
            kind,
            input: None,
            output: None,
            reference: None,
            source: None,
            start: None,
            stop: None,
            points: None,
            signal: None,
            time: None,
            rate: None,
            driver: None,
            load: None,
            volume: None,
            oversample: None,
            cabinet: None,
            output_full_scale: None,
            levels: None,
            reltol: None,
            temperature: None,
            limit: None,
            controls: BTreeMap::new(),
            sweep: None,
        }
    }

    /// What is wrong with the settings themselves, whatever the circuit.
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        let name_fits = !self.name.is_empty()
            && self.name.len() <= 40
            && self
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !name_fits {
            found.push(format!(
                "`{}` is not a name for an analysis: use up to 40 letters, digits, `-` and `_`",
                self.name
            ));
        }
        let set: [(&str, bool); 9] = [
            ("input", self.input.is_some()),
            ("output", self.output.is_some()),
            ("reference", self.reference.is_some()),
            ("source", self.source.is_some()),
            ("start", self.start.is_some()),
            ("stop", self.stop.is_some()),
            ("points", self.points.is_some()),
            ("signal", self.signal.is_some()),
            ("time", self.time.is_some()),
        ];
        let applies = self.kind.fields();
        let more = [
            ("rate", self.rate.is_some()),
            ("driver", self.driver.is_some()),
            ("load", self.load.is_some()),
            ("volume", self.volume.is_some()),
            ("oversample", self.oversample.is_some()),
            ("cabinet", self.cabinet.is_some()),
            ("output_full_scale", self.output_full_scale.is_some()),
            ("levels", self.levels.is_some()),
        ];
        for (field, is_set) in set.into_iter().chain(more) {
            if is_set && !applies.contains(&field) {
                found.push(format!(
                    "`{field}` means nothing to {} analysis ({})",
                    article(self.kind.name()),
                    self.kind.phrase()
                ));
            }
        }
        let range = if self.kind == Kind::Dc {
            Unit::Volt
        } else {
            Unit::Hertz
        };
        let mut check =
            |name: &str, written: Option<&Amount>, unit: Unit, positive: bool| match amount(
                name, written, unit, 1.0,
            ) {
                Err(problem) => found.push(problem),
                Ok(value) if positive && value <= 0.0 => {
                    found.push(format!("`{name}` must be more than nothing"));
                }
                Ok(_) => {}
            };
        check("start", self.start.as_ref(), range, range == Unit::Hertz);
        check("stop", self.stop.as_ref(), range, range == Unit::Hertz);
        check("time", self.time.as_ref(), Unit::Second, true);
        check("rate", self.rate.as_ref(), Unit::Hertz, true);
        check("limit", self.limit.as_ref(), Unit::Second, true);
        check(
            "output_full_scale",
            self.output_full_scale.as_ref(),
            Unit::Volt,
            true,
        );
        // What is found while `check` still holds the list.
        let mut later = Vec::new();
        for (name, termination, kinds) in [
            ("driver", &self.driver, &SOURCE_KINDS[..]),
            ("load", &self.load, &LOAD_KINDS[..]),
        ] {
            let Some(termination) = termination else {
                continue;
            };
            for (part, written, unit) in [
                ("resistance", &termination.resistance, Unit::Ohm),
                ("inductance", &termination.inductance, Unit::Henry),
                ("capacitance", &termination.capacitance, Unit::Farad),
            ] {
                let written = written.as_deref().map(Amount::from);
                check(&format!("{name}.{part}"), written.as_ref(), unit, false);
            }
            if !kinds.contains(&termination.kind.as_str()) {
                later.push(format!(
                    "`{name}.kind` is `{}`; it is one of {}",
                    termination.kind,
                    kinds.join(", ")
                ));
            }
        }
        if let Some(volume) = &self.volume {
            check("volume.pot", Some(&volume.pot), Unit::Ohm, true);
            if !(0.0..=1.0).contains(&volume.at) {
                later.push(format!(
                    "`volume.at` is {}; it is from 0 (silent) to 1 (full up)",
                    volume.at
                ));
            }
        }
        match &self.signal {
            Some(Signal::Sine {
                frequency,
                amplitude,
            })
            | Some(Signal::Burst {
                frequency,
                amplitude,
                ..
            }) => {
                check("signal.frequency", Some(frequency), Unit::Hertz, true);
                check("signal.amplitude", Some(amplitude), Unit::Volt, false);
            }
            Some(Signal::TwoTone {
                frequencies,
                amplitude,
            }) => {
                for frequency in frequencies {
                    check("signal.frequencies", Some(frequency), Unit::Hertz, true);
                }
                check("signal.amplitude", Some(amplitude), Unit::Volt, false);
            }
            Some(Signal::Step { from, to, at, rise }) => {
                check("signal.from", Some(from), Unit::Volt, false);
                check("signal.to", Some(to), Unit::Volt, false);
                check("signal.at", at.as_ref(), Unit::Second, false);
                check("signal.rise", rise.as_ref(), Unit::Second, true);
            }
            Some(Signal::Clip { file, full_scale }) => {
                check("signal.full_scale", full_scale.as_ref(), Unit::Volt, true);
                if !in_audio(file) {
                    found.push(format!(
                        "`signal.file` is `{file}`; name a WAV file in the project's `audio/`"
                    ));
                }
            }
            Some(Signal::Sound { name, full_scale }) => {
                check("signal.full_scale", full_scale.as_ref(), Unit::Volt, true);
                if let Some(problem) = crate::sound::name_problem(name) {
                    found.push(format!("`signal.name`: {problem}"));
                }
            }
            Some(Signal::Generator(generated)) => found.append(&mut generated.problems()),
            None => {}
        }
        found.append(&mut later);
        if let Some(cabinet) = self.cabinet.as_deref().filter(|file| !in_audio(file)) {
            found.push(format!(
                "`cabinet` is `{cabinet}`; name a WAV file in the project's `audio/`"
            ));
        }
        if self.kind == Kind::Render
            && !matches!(
                self.signal,
                Some(Signal::Clip { .. } | Signal::Sound { .. } | Signal::Generator(_))
            )
        {
            found.push(
                "a render plays a sound through the circuit: give `signal` as \
                 {\"kind\": \"clip\", \"file\": a WAV in the project's `audio/`}, as \
                 {\"kind\": \"sound\", \"name\": a sound of the library} or as a \
                 {\"kind\": \"generator\", ...}"
                    .to_owned(),
            );
        }
        if self
            .oversample
            .is_some_and(|times| ![1, 2, 4, 8].contains(&times))
        {
            found.push("`oversample` is 1, 2, 4 or 8".to_owned());
        }
        if let Some(Signal::Burst { cycles: 0, .. }) = &self.signal {
            found.push("`signal.cycles` must be at least 1".to_owned());
        }
        if self.kind == Kind::Transfer && !matches!(self.signal, None | Some(Signal::Sine { .. })) {
            found.push("a transfer curve is traced with a sine: give `signal` as one".to_owned());
        }
        if self.kind == Kind::Dissipation
            && !matches!(self.signal, None | Some(Signal::Sine { .. }))
        {
            found.push("dissipation is found under a sine: give `signal` as one".to_owned());
        }
        if self.levels.as_ref().is_some_and(|levels| {
            levels.is_empty()
                || levels.len() > 12
                || levels
                    .iter()
                    .any(|level| !(level.is_finite() && *level > 0.0 && *level <= 1.0))
        }) {
            found.push(
                "`levels` are shares of the signal's amplitude, each above 0 and at most 1, and \
                 at most 12 of them"
                    .to_owned(),
            );
        }
        if self.points == Some(0) {
            found.push("`points` must be at least 1".to_owned());
        }
        if self
            .reltol
            .is_some_and(|reltol| !(1e-9..=1e-2).contains(&reltol))
        {
            found.push("`reltol` must be from 1e-9 to 0.01".to_owned());
        }
        if self
            .temperature
            .is_some_and(|degrees| !(COLDEST..=HOTTEST).contains(&degrees))
        {
            found.push(format!(
                "`temperature` must be from {COLDEST} to {HOTTEST} degrees Celsius"
            ));
        }
        if let Some(sweep) = &self.sweep {
            if sweep.values.as_ref().is_some_and(Vec::is_empty) {
                found.push("`sweep.values` is empty".to_owned());
            }
            if sweep.steps.is_some_and(|steps| !(2..=50).contains(&steps)) {
                found.push("`sweep.steps` must be from 2 to 50".to_owned());
            }
            if sweep
                .values
                .as_ref()
                .is_some_and(|values| values.len() > 50)
            {
                found.push("`sweep.values` has more than 50 settings".to_owned());
            }
        }
        found
    }

    /// The settings in a line, for a list.
    pub fn brief(&self) -> String {
        let mut said = vec![self.kind.phrase().to_owned()];
        let mut range = |from: &Option<Amount>, to: &Option<Amount>| {
            if let (Some(from), Some(to)) = (from, to) {
                said.push(format!("{from} to {to}"));
            }
        };
        range(&self.start, &self.stop);
        match &self.signal {
            Some(Signal::Sine {
                frequency,
                amplitude,
            }) => said.push(format!("sine {frequency} {amplitude}")),
            Some(Signal::TwoTone {
                frequencies: [first, second],
                amplitude,
            }) => said.push(format!("two tones {first} and {second}, {amplitude} each")),
            Some(Signal::Step { from, to, .. }) => said.push(format!("step {from} to {to}")),
            Some(Signal::Burst {
                frequency,
                amplitude,
                cycles,
            }) => said.push(format!("burst of {cycles} cycles {frequency} {amplitude}")),
            Some(Signal::Clip { file, .. }) => said.push(format!("clip {file}")),
            Some(Signal::Sound { name, .. }) => said.push(format!("sound {name}")),
            Some(Signal::Generator(generated)) => said.push(generated.said()),
            None => {}
        }
        if let Some(time) = &self.time {
            said.push(format!("for {time}"));
        }
        if let Some(output) = &self.output {
            said.push(format!("at {output}"));
        }
        if let Some(driver) = &self.driver {
            said.push(format!("from a {} source", driver.kind));
        }
        if let Some(volume) = &self.volume {
            said.push(format!("volume at {}", volume.at));
        }
        if let Some(load) = &self.load {
            said.push(format!("into a {} load", load.kind));
        }
        if let Some(cabinet) = &self.cabinet {
            said.push(format!("then cabinet {cabinet}"));
        }
        for (control, setting) in &self.controls {
            said.push(format!("{control} at {setting}"));
        }
        if let Some(sweep) = &self.sweep {
            said.push(format!("over {}", sweep.control));
        }
        said.join(", ")
    }
}

fn article(word: &str) -> String {
    let an = word.starts_with(['a', 'e', 'i', 'o']);
    format!("{} {word}", if an { "an" } else { "a" })
}

/// `analysis.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Analyses {
    pub format: u32,
    #[serde(default)]
    pub analyses: Vec<Analysis>,
}

impl Default for Analyses {
    fn default() -> Self {
        Self {
            format: FORMAT,
            analyses: Vec::new(),
        }
    }
}

impl Analyses {
    /// Reads the file's text.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let read: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if read.format != FORMAT {
            return Err(format!(
                "its format is {}, and this build reads format {FORMAT}",
                read.format
            ));
        }
        Ok(read)
    }

    /// The file's text: the same for the same settings.
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("settings are plain data");
        text.push('\n');
        text
    }

    /// One of every kind with its usual settings, named after the kind.
    /// They are there without being written down. A render has none: it
    /// plays a clip, and only the project can say which. Nor has a
    /// dissipation: only the project can say what level is full power.
    pub fn usual() -> Vec<Analysis> {
        Kind::ALL
            .iter()
            .filter(|kind| !matches!(kind, Kind::Render | Kind::Dissipation))
            .map(|kind| Analysis::new(kind.name(), *kind))
            .collect()
    }

    /// An analysis by name: the file's, or the usual one of that name.
    pub fn get(&self, name: &str) -> Option<Analysis> {
        self.analyses
            .iter()
            .find(|analysis| analysis.name == name)
            .cloned()
            .or_else(|| Self::usual().into_iter().find(|usual| usual.name == name))
    }

    /// Every analysis there is to run: the file's, then the usual ones
    /// the file does not replace.
    pub fn all(&self) -> Vec<Analysis> {
        let mut all = self.analyses.clone();
        for usual in Self::usual() {
            if !all.iter().any(|analysis| analysis.name == usual.name) {
                all.push(usual);
            }
        }
        all
    }

    /// Adds an analysis, or replaces the one of its name. `false` if it
    /// was there and the same.
    pub fn set(&mut self, analysis: Analysis) -> bool {
        match self
            .analyses
            .iter_mut()
            .find(|existing| existing.name == analysis.name)
        {
            Some(existing) if *existing == analysis => false,
            Some(existing) => {
                *existing = analysis;
                true
            }
            None => {
                self.analyses.push(analysis);
                true
            }
        }
    }

    /// Takes an analysis out. `false` if the file has none of that name.
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.analyses.len();
        self.analyses.retain(|analysis| analysis.name != name);
        self.analyses.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_and_written_the_same() {
        let text = r#"{
  "format": 1,
  "analyses": [
    {
      "name": "response",
      "kind": "ac",
      "output": "out",
      "start": "20Hz",
      "stop": "20kHz",
      "points": 30
    },
    {
      "name": "clipping",
      "kind": "tran",
      "signal": {
        "kind": "sine",
        "frequency": "1kHz",
        "amplitude": "500mV"
      },
      "time": "20ms",
      "controls": {
        "RV1": 1.0
      },
      "sweep": {
        "control": "SW1",
        "values": [
          "1",
          "2"
        ]
      }
    }
  ]
}
"#;
        let read = Analyses::from_json(text).unwrap();
        assert_eq!(read.to_json(), text);
        assert_eq!(read.analyses[0].problems(), Vec::<String>::new());
        assert_eq!(read.analyses[1].problems(), Vec::<String>::new());
        assert_eq!(
            read.analyses[0].brief(),
            "frequency response, 20Hz to 20kHz, at out"
        );
        assert_eq!(
            read.analyses[1].brief(),
            "transient, sine 1kHz 500mV, for 20ms, RV1 at 1, over SW1"
        );
        // The file a new project starts with.
        assert_eq!(
            Analyses::from_json("{\n  \"format\": 1,\n  \"analyses\": []\n}\n").unwrap(),
            Analyses::default()
        );
        assert_eq!(
            Analyses::from_json("{\"format\": 2}").unwrap_err(),
            "its format is 2, and this build reads format 1"
        );
    }

    #[test]
    fn numbers_are_read_as_quantities() {
        let read: Analysis = serde_json::from_str(
            r#"{"name": "a", "kind": "ac", "start": 20, "stop": "20k", "points": 10}"#,
        )
        .unwrap();
        assert_eq!(read.start, Some(Amount::from("20")));
        assert_eq!(
            amount("stop", read.stop.as_ref(), Unit::Hertz, 0.0),
            Ok(2e4)
        );
        assert_eq!(amount("time", None, Unit::Second, 0.02), Ok(0.02));
        assert_eq!(
            amount("time", Some(&Amount::from("20ms")), Unit::Second, 0.0),
            Ok(0.02)
        );
    }

    #[test]
    fn the_usual_analyses_are_there_unless_replaced() {
        let mut file = Analyses::default();
        let names = |file: &Analyses| -> Vec<String> {
            file.all()
                .into_iter()
                .map(|analysis| analysis.name)
                .collect()
        };
        assert_eq!(
            names(&file),
            ["op", "ac", "tran", "dc", "transfer", "noise"]
        );
        assert_eq!(file.get("ac").unwrap().kind, Kind::Ac);
        assert_eq!(file.get("nothing"), None);
        let mut wide = Analysis::new("ac", Kind::Ac);
        wide.stop = Some(Amount::from("1MHz"));
        assert!(file.set(wide.clone()));
        assert!(!file.set(wide.clone()));
        assert_eq!(file.get("ac"), Some(wide));
        assert_eq!(
            names(&file),
            ["ac", "op", "tran", "dc", "transfer", "noise"]
        );
        assert!(file.remove("ac"));
        assert!(!file.remove("ac"));
        assert_eq!(file.get("ac"), Some(Analysis::new("ac", Kind::Ac)));
    }

    #[test]
    fn settings_that_cannot_be_are_said() {
        let read: Analysis = serde_json::from_str(
            r#"{"name": "my run", "kind": "op", "start": "20Hz", "time": "soon",
                "signal": {"kind": "clip", "file": "../secret.wav"},
                "reltol": 0.5, "sweep": {"control": "RV1", "steps": 1}}"#,
        )
        .unwrap();
        assert_eq!(
            read.problems(),
            [
                "`my run` is not a name for an analysis: use up to 40 letters, digits, `-` and `_`",
                "`start` means nothing to an op analysis (operating point)",
                "`signal` means nothing to an op analysis (operating point)",
                "`time` means nothing to an op analysis (operating point)",
                "`time` is `soon`, which is not a time; write it like 20m, 1 or 500us",
                "`signal.file` is `../secret.wav`; name a WAV file in the project's `audio/`",
                "`reltol` must be from 1e-9 to 0.01",
                "`sweep.steps` must be from 2 to 50",
            ]
        );
        let unknown = serde_json::from_str::<Analysis>(r#"{"name": "a", "kind": "ac", "stpo": 1}"#);
        assert!(
            unknown
                .unwrap_err()
                .to_string()
                .contains("unknown field `stpo`")
        );
        let square: Analysis = serde_json::from_str(
            r#"{"name": "t", "kind": "transfer", "signal": {"kind": "step", "from": 0, "to": 1}}"#,
        )
        .unwrap();
        assert_eq!(
            square.problems(),
            ["a transfer curve is traced with a sine: give `signal` as one"]
        );
        // A dissipation is found under a sine, at shares of its level;
        // and there is no usual one.
        let heat: Analysis = serde_json::from_str(
            r#"{"name": "h", "kind": "dissipation", "output": "out", "levels": [0.5, 1.5],
                "signal": {"kind": "step", "from": 0, "to": 1}}"#,
        )
        .unwrap();
        assert_eq!(
            heat.problems(),
            [
                "`output` means nothing to a dissipation analysis (dissipation under signal)",
                "dissipation is found under a sine: give `signal` as one",
                "`levels` are shares of the signal's amplitude, each above 0 and at most 1, and \
                 at most 12 of them",
            ]
        );
        let levels: Analysis =
            serde_json::from_str(r#"{"name": "t", "kind": "tran", "levels": [1]}"#).unwrap();
        assert_eq!(
            levels.problems(),
            ["`levels` means nothing to a tran analysis (transient)"]
        );
        assert!(Analyses::default().get("dissipation").is_none());
    }
}
