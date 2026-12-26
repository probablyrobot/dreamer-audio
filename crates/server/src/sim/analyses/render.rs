//! A clip of sound through the circuit, written as sound.
//!
//! The clip is the voltage of the input's source: what a pickup makes
//! before its own resistance, inductance, volume control and cable, or
//! what a line source makes before its output resistance. The circuit is
//! simulated several times faster than the sound's rate, so that what
//! clipping makes above the top of hearing is there to be filtered off
//! and does not fold back under it. What comes out is brought down to
//! the sound's rate and written beside the clip as it went in, both in
//! the cache.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use daudio_core::analysis::Signal;
use daudio_core::circuit::{Circuit, Unit};
use daudio_core::netlist::hash_of;
use daudio_dsp::level::level;
use daudio_dsp::wav::{self, Format, Wav};
use daudio_dsp::{decibels, filter, resample};

use super::super::report::{Column, Rendered, RunError, Table, db, eng};
use super::{Bench, Driven, Part};

/// The most points one run gives.
const MOST_POINTS: f64 = 4e6;

/// The envelope's step, in seconds.
const ENVELOPE_STEP: f64 = 0.01;

fn settings(problem: String) -> RunError {
    RunError::Settings(vec![problem])
}

/// Samples cut or filled out with nothing to a length.
fn exactly(mut samples: Vec<f64>, count: usize) -> Vec<f64> {
    samples.resize(count, 0.0);
    samples
}

/// The largest size among samples.
fn peak_of(samples: &[f64]) -> f64 {
    samples
        .iter()
        .fold(0.0, |most, sample| most.max(sample.abs()))
}

/// `1.20 V peak (-4.4 dBFS), 310 mV rms`.
fn said_level(samples: &[f64], full_scale: f64) -> String {
    let found = level(samples);
    format!(
        "{} peak ({}FS), {} rms",
        eng(peak_of(samples), "V"),
        db(decibels(peak_of(samples) / full_scale)),
        eng(found.ac_rms, "V")
    )
}

/// Writes sound once: a file that is there already is what would be
/// written, since its name is the hash of what made it.
fn keep(file: &Path, samples: &[f64], full_scale: f64, rate: u32) -> Result<(), RunError> {
    if file.exists() {
        return Ok(());
    }
    let io = |error: std::io::Error| RunError::Io(format!("{}: {error}", file.display()));
    let sound = Wav {
        rate,
        channels: vec![
            samples
                .iter()
                .map(|sample| (sample / full_scale) as f32)
                .collect(),
        ],
    };
    if let Some(directory) = file.parent() {
        std::fs::create_dir_all(directory).map_err(io)?;
    }
    // Whole or not at all: written beside, then moved into place.
    let beside = file.with_extension(format!("{}.part", std::process::id()));
    std::fs::write(&beside, wav::write(&sound, Format::Float32)).map_err(io)?;
    std::fs::rename(&beside, file).map_err(io)
}

impl Bench<'_> {
    /// The sound a signal names, with the voltage its full scale stands
    /// for and what to call it: a clip of the project's `audio/`, or a
    /// sound of the library.
    pub(super) fn heard(&self, signal: &Signal) -> Result<(Wav, f64, String), RunError> {
        match signal {
            Signal::Clip { file, full_scale } => {
                let scale =
                    self.quantity("signal.full_scale", full_scale.as_ref(), Unit::Volt, 1.0)?;
                let (clip, _) = self.sound(file, "clip")?;
                Ok((clip, scale, format!("`{file}`")))
            }
            Signal::Sound { name, full_scale } => {
                let played = self
                    .played
                    .as_ref()
                    .ok_or_else(|| settings(format!("the sound `{name}` was not read")))?;
                let scale = self.quantity(
                    "signal.full_scale",
                    full_scale.as_ref(),
                    Unit::Volt,
                    played.scale,
                )?;
                Ok((played.sound.clone(), scale, format!("the sound `{name}`")))
            }
            _ => Err(settings("that signal is not a sound".to_owned())),
        }
    }

    /// A WAV of the project's `audio/`.
    pub(super) fn sound(&self, file: &str, what: &str) -> Result<(Wav, Vec<u8>), RunError> {
        let path = self.directory.join("audio").join(file);
        let bytes = std::fs::read(&path).map_err(|error| {
            settings(format!("the {what} `audio/{file}` cannot be read: {error}"))
        })?;
        let sound = wav::read(&bytes)
            .map_err(|error| settings(format!("the {what} `audio/{file}`: {error}")))?;
        Ok((sound, bytes))
    }

    pub(super) async fn render(&self, circuit: &Circuit) -> Result<Part, RunError> {
        let analysis = self.analysis;
        let scale = match &analysis.signal {
            Some(signal @ (Signal::Clip { .. } | Signal::Sound { .. })) => self.heard(signal)?.1,
            Some(Signal::Generator(generated)) => self.quantity(
                "signal.full_scale",
                generated.full_scale.as_ref(),
                Unit::Volt,
                1.0,
            )?,
            _ => {
                return Err(settings(
                    "a render plays a sound through the circuit: give `signal` as a clip, a \
                     sound of the library or a generator"
                        .to_owned(),
                ));
            }
        };
        let out_scale = self.quantity(
            "output_full_scale",
            analysis.output_full_scale.as_ref(),
            Unit::Volt,
            scale,
        )?;
        let rate = self
            .quantity("rate", analysis.rate.as_ref(), Unit::Hertz, 48e3)?
            .round();
        if !(8e3..=192e3).contains(&rate) {
            return Err(settings(format!(
                "`rate` is {}; sound is written at 8 kHz to 192 kHz",
                eng(rate, "Hz")
            )));
        }
        let times = f64::from(analysis.oversample.unwrap_or(4));
        let fast = rate * times;
        let asked = match &analysis.time {
            Some(time) => Some(self.quantity("time", Some(time), Unit::Second, 0.0)?),
            None => None,
        };
        let too_long = |length: f64| -> Result<(), RunError> {
            if length * fast > MOST_POINTS {
                return Err(settings(format!(
                    "{} of sound at {}, simulated at {}, is {:.1} million points, and a run \
                     gives at most {:.0}: that is {} of it. Give a shorter `time`, or a lower \
                     `oversample` or `rate`",
                    eng(length, "s"),
                    eng(rate, "Hz"),
                    eng(fast, "Hz"),
                    length * fast / 1e6,
                    MOST_POINTS / 1e6,
                    eng(MOST_POINTS / fast, "s"),
                )));
            }
            Ok(())
        };
        // The source's voltage, the rate it is given at, and how long.
        let (source, own, length, played): (Vec<f64>, f64, f64, String) = match &analysis.signal {
            Some(Signal::Generator(generated)) => {
                let made = crate::generator::generator(generated).map_err(RunError::Settings)?;
                // Long enough to hear, if the settings do not say.
                let length = asked.unwrap_or_else(|| generated.seconds().max(2.0));
                too_long(length)?;
                // Made at the simulation's own rate: nothing is between
                // the generator and the circuit.
                let volts =
                    crate::generator::volts(&made, fast, length).map_err(RunError::Settings)?;
                (volts, fast, length, generated.said())
            }
            Some(signal @ (Signal::Clip { .. } | Signal::Sound { .. })) => {
                let (clip, _, called) = self.heard(signal)?;
                // From its first sample to its last.
                let frames = clip.channels.first().map_or(0, Vec::len);
                let whole = frames.saturating_sub(1) as f64 / f64::from(clip.rate.max(1));
                let length = asked.unwrap_or(whole).min(whole);
                too_long(length)?;
                let own = f64::from(clip.rate);
                let taken = ((length * own).ceil() as usize + 1).min(frames);
                let source: Vec<f64> = clip.mono()[..taken]
                    .iter()
                    .map(|sample| f64::from(*sample) * scale)
                    .collect();
                if source.len() < 2 {
                    return Err(settings(format!("{called} has no sound in it")));
                }
                (source, own, length, called)
            }
            _ => return Err(settings("a render needs its `signal`".to_owned())),
        };

        // The source's voltage at the rate of the simulation, point by
        // point: between two of them the source moves in a straight line.
        let points = (length * fast + 1e-6).floor() as usize + 1;
        let driven = Driven::Samples {
            volts: Arc::new(exactly(
                if own == fast {
                    source.clone()
                } else {
                    resample::to_rate(&source, own, fast)
                },
                points,
            )),
            rate: fast,
        };
        let waves = self.waves(circuit, &driven, length, fast).await?;
        let mut part = Part::new();
        part.ran(&waves.outcome);
        let (name, unit, out) = waves.output();
        if unit != "V" {
            return Err(settings(format!(
                "`{name}` is a current, and sound is written from a voltage: give `output` as \
                 an output port, a net, or a probe of a voltage"
            )));
        }

        // Down to the sound's rate: what is above half of it is taken
        // off first.
        let count = (length * rate + 1e-6).floor() as usize + 1;
        let dry = exactly(resample::to_rate(out, fast, rate), count);
        let went_in = exactly(resample::to_rate(&source, own, rate), count);

        // A cabinet, after the simulation: the circuit never saw it.
        let mut cabinet_key = String::new();
        let heard = match &analysis.cabinet {
            None => None,
            Some(cabinet) => {
                let (sound, bytes) = self.sound(cabinet, "cabinet")?;
                cabinet_key = hash_of(
                    &bytes
                        .iter()
                        .map(|byte| char::from(*byte))
                        .collect::<String>(),
                );
                let answer: Vec<f64> = sound.mono().iter().map(|s| f64::from(*s)).collect();
                let answer = resample::to_rate(&answer, f64::from(sound.rate), rate);
                Some(exactly(filter::convolved(&dry, &answer), count))
            }
        };

        // In the cache, under the hash of everything that made them. The
        // cabinet makes only the file that went through it.
        let key = hash_of(&format!(
            "{}\n{name}\n{rate}\n{fast}\n{length}\n{scale}\n{out_scale}",
            waves.netlist
        ));
        let directory: PathBuf = self.runner.kept().join("audio");
        let file_of = |what: &str| match what {
            "cabinet" => directory.join(format!("{key}-cabinet-{}.wav", &cabinet_key[..12])),
            _ => directory.join(format!("{key}-{what}.wav")),
        };
        let rate_whole = rate as u32;
        keep(&file_of("in"), &went_in, scale, rate_whole)?;
        keep(&file_of("out"), &dry, out_scale, rate_whole)?;
        if let Some(heard) = &heard {
            keep(&file_of("cabinet"), heard, out_scale, rate_whole)?;
        }

        let last = heard.as_deref().unwrap_or(&dry);
        let peak = peak_of(last);
        part.headline = format!("{name} {}", said_level(last, out_scale));
        part.summary.push(format!(
            "{name}: {}; full scale is {}",
            said_level(&dry, out_scale),
            eng(out_scale, "V")
        ));
        if let (Some(heard), Some(cabinet)) = (&heard, &analysis.cabinet) {
            part.summary.push(format!(
                "{name} through the cabinet `{cabinet}`: {}. The cabinet is applied to the \
                 sound after the run: it is outside the simulation, and the circuit is not \
                 loaded by it",
                said_level(heard, out_scale)
            ));
        }
        part.summary.push(format!(
            "the source's own voltage: {}; full scale is {}",
            said_level(&went_in, scale),
            eng(scale, "V")
        ));
        part.summary.push(format!(
            "{} of {played} at {}, simulated at {}",
            eng(length, "s"),
            eng(rate, "Hz"),
            eng(fast, "Hz")
        ));
        let written = |what: &str| file_of(what).display().to_string();
        part.summary.push(format!(
            "sound: {}",
            written(if heard.is_some() { "cabinet" } else { "out" })
        ));
        if heard.is_some() {
            part.summary
                .push(format!("without the cabinet: {}", written("out")));
        }
        part.summary
            .push(format!("the sound as it went in: {}", written("in")));
        if peak > out_scale {
            part.note(format!(
                "the output passes full scale by {}: the file holds it, being floating point, \
                 but it clips when played as it is. Say `output_full_scale` ({} or more) to \
                 write it lower",
                db(decibels(peak / out_scale)),
                eng(peak, "V")
            ));
        }
        let from_file = matches!(
            analysis.signal,
            Some(Signal::Clip { .. } | Signal::Sound { .. })
        );
        if from_file && peak_of(&source) >= scale * 0.999 {
            part.note(format!(
                "{played} reaches its own full scale: it may have been clipped when \
                 it was recorded"
            ));
        }
        if !from_file && peak_of(&source) > scale {
            part.note(format!(
                "the generator's signal peaks at {}, past its full scale of {}: the file of \
                 what went in holds it, being floating point, but it clips when played as \
                 it is. Say `signal.full_scale` to write it lower",
                eng(peak_of(&source), "V"),
                eng(scale, "V")
            ));
        }
        let rest = level(&dry).mean;
        if rest.abs() > out_scale * 0.01 {
            part.note(format!(
                "`{name}` rests at {}, and the sound is written with that in it: take the \
                 output after a coupling capacitor to be rid of it",
                eng(rest, "V")
            ));
        }

        // How loud it is as it goes: the largest of each hundredth of a
        // second, for seeing the dynamics without the samples.
        let step = ((rate * ENVELOPE_STEP).round() as usize).max(1);
        let largest = |samples: &[f64]| samples.chunks(step).map(peak_of).collect::<Vec<f64>>();
        let mut columns = vec![
            Column::new(
                "time",
                "s",
                (0..count.div_ceil(step))
                    .map(|n| (n * step) as f64 / rate)
                    .collect(),
            ),
            Column::new("in", "V", largest(&went_in)),
            Column::new(name, "V", largest(&dry)),
        ];
        if let Some(heard) = &heard {
            columns.push(Column::new("cabinet", "V", largest(heard)));
        }
        part.tables.push(Table {
            name: "envelope".to_owned(),
            rows: Vec::new(),
            columns,
        });
        part.audio = Some(Rendered {
            at: None,
            clip: played.replace('`', ""),
            input: written("in"),
            output: written(if heard.is_some() { "cabinet" } else { "out" }),
            dry: heard.is_some().then(|| written("out")),
            cabinet: analysis.cabinet.clone(),
            rate: rate_whole,
            seconds: (count - 1) as f64 / rate,
            full_scale: scale,
            output_full_scale: out_scale,
        });
        Ok(part)
    }
}
