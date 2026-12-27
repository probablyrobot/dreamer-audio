//! The signal generator: what its settings make.
//!
//! The settings are `daudio_core::generator::Generated`, as an analysis
//! writes them; the samples are `daudio_dsp::generator`'s. This is the
//! one place that turns the first into the second, so a transient run's
//! stimulus, a render's input, a clip made from it and the picture a
//! pane shows are the same signal.

use daudio_core::analysis::Amount;
use daudio_core::circuit::{Unit, parse_quantity};
use daudio_core::generator::{Generated, Level, chord, level, note, tone_set};
use daudio_core::results::eng;
use daudio_dsp::generator::{Generator, Tone, Wave};
use serde::Serialize;

/// The generator its settings describe, or what is wrong with them.
pub fn generator(settings: &Generated) -> Result<Generator, Vec<String>> {
    let problems = settings.problems();
    if !problems.is_empty() {
        return Err(problems);
    }
    let quantity = |written: &Option<Amount>, unit: Unit, usual: f64| {
        written
            .as_ref()
            .and_then(|written| parse_quantity(&written.0, unit))
            .unwrap_or(usual)
    };
    let frequency_or = |usual: f64| {
        settings
            .note
            .as_deref()
            .and_then(note)
            .unwrap_or_else(|| quantity(&settings.frequency, Unit::Hertz, usual))
    };
    let frequency = frequency_or(1000.0);
    let seed = settings.seed.unwrap_or(1);
    let tone = |frequency: f64, level: f64| Tone {
        frequency,
        level,
        phase: 0.0,
    };
    // Tones are sized so that the most they can add up to is the level.
    let together = |tones: Vec<Tone>| {
        let most: f64 = tones.iter().map(|tone| tone.level).sum();
        Wave::Tones(
            tones
                .into_iter()
                .map(|each| tone(each.frequency, each.level / most))
                .collect(),
        )
    };
    let position = settings.position.unwrap_or(0.15);
    let decay = quantity(&settings.decay, Unit::Second, 2.0);
    let wave = match settings.wave.as_str() {
        "sine" => Wave::Sine { frequency },
        "square" => Wave::Square {
            frequency,
            duty: settings.duty.unwrap_or(0.5),
        },
        "pulse" => {
            let width = quantity(&settings.width, Unit::Second, 0.0);
            if width * frequency >= 1.0 {
                return Err(vec![format!(
                    "`signal.width` is {}, and a cycle of {} is only {} long",
                    eng(width, "s"),
                    eng(frequency, "Hz"),
                    eng(1.0 / frequency, "s")
                )]);
            }
            Wave::Square {
                frequency,
                duty: width * frequency,
            }
        }
        "triangle" => Wave::Triangle { frequency },
        "sawtooth" => Wave::Sawtooth { frequency },
        "white" => Wave::White { seed },
        "pink" => Wave::Pink { seed },
        "multitone" => together(match (&settings.tones, &settings.set) {
            (Some(tones), _) => tones
                .iter()
                .map(|each| {
                    tone(
                        quantity(&Some(each.frequency.clone()), Unit::Hertz, 1000.0),
                        10f64.powf(each.level.unwrap_or(0.0) / 20.0),
                    )
                })
                .collect(),
            (None, set) => set
                .as_deref()
                .and_then(tone_set)
                .unwrap_or_default()
                .into_iter()
                .map(|frequency| tone(frequency, 1.0))
                .collect(),
        }),
        "smpte" => together(vec![tone(60.0, 4.0), tone(7000.0, 1.0)]),
        "ccif" => together(vec![tone(19_000.0, 1.0), tone(20_000.0, 1.0)]),
        "sweep" => Wave::Sweep {
            start: quantity(&settings.start, Unit::Hertz, 20.0),
            stop: quantity(&settings.stop, Unit::Hertz, 20e3),
            linear: settings.linear.unwrap_or(false),
        },
        "burst" => Wave::Burst {
            frequency,
            cycles: settings.cycles.unwrap_or(10.0),
            edge: settings.edge.unwrap_or(0.0),
        },
        "impulse" => Wave::Impulse {
            at: quantity(&settings.at, Unit::Second, 1e-3),
        },
        "step" => Wave::Step {
            at: quantity(&settings.at, Unit::Second, 1e-3),
            rise: quantity(&settings.rise, Unit::Second, 0.0),
        },
        "pluck" => Wave::Pluck {
            // A guitar's lowest string, if no note is given.
            frequencies: vec![frequency_or(82.406_889)],
            apart: 0.0,
            position,
            decay,
            seed,
        },
        "strum" => Wave::Pluck {
            frequencies: settings
                .chord
                .as_deref()
                .and_then(chord)
                .unwrap_or_default(),
            apart: quantity(&settings.apart, Unit::Second, 0.03),
            position,
            decay,
            seed,
        },
        other => return Err(vec![format!("`signal.wave` is `{other}`")]),
    };
    let mut made = Generator::new(wave, 1.0);
    let full_scale = quantity(&settings.full_scale, Unit::Volt, 1.0);
    let written = settings.level.as_deref().unwrap_or("100mV");
    made.amplitude = match level(written) {
        Some(Level::Peak(volts)) => volts,
        Some(Level::OfFullScale(part)) => part * full_scale,
        Some(Level::Rms(volts)) => match made.crest() {
            Some(crest) => volts * crest,
            None => {
                return Err(vec![format!(
                    "`signal.level` is `{written}`, a root mean square, and a `{}` has no \
                     steady level to have one: give its peak, like `100mV` or `-6dBFS`",
                    settings.wave
                )]);
            }
        },
        None => return Err(vec![format!("`signal.level` is `{written}`")]),
    };
    made.offset = quantity(&settings.offset, Unit::Volt, 0.0);
    made.phase = settings.phase.unwrap_or(0.0).to_radians();
    made.fade_in = quantity(&settings.fade_in, Unit::Second, 0.0);
    made.fade_out = quantity(&settings.fade_out, Unit::Second, 0.0);
    Ok(made)
}

/// What it is as SPICE writes a source, where SPICE has the same thing:
/// a sine with nothing done to it but an offset and a phase.
pub fn written(made: &Generator) -> Option<String> {
    let Wave::Sine { frequency } = &made.wave else {
        return None;
    };
    (made.fade_in == 0.0 && made.fade_out == 0.0).then(|| {
        format!(
            "DC {offset:e} SIN({offset:e} {amplitude:e} {frequency:e} 0 0 {phase:e})",
            offset = made.offset,
            amplitude = made.amplitude,
            phase = made.phase.to_degrees()
        )
    })
}

/// Its volts, `rate` samples a second for `seconds`, from the first
/// sample to the last. Refused when the signal reaches higher than
/// samples at that rate can follow: a source moves in a straight line
/// from one sample to the next, and under four of them to a cycle that
/// is no longer the waveform.
pub fn volts(made: &Generator, rate: f64, seconds: f64) -> Result<Vec<f64>, Vec<String>> {
    if let Some(top) = made.top().filter(|top| top * 4.0 > rate) {
        return Err(vec![format!(
            "the signal reaches {}, and at a `rate` of {} that is under four samples to a \
             cycle: give a `rate` of {} or more",
            eng(top, "Hz"),
            eng(rate, "Hz"),
            eng(top * 4.0, "Hz")
        )]);
    }
    let count = (seconds * rate + 1e-6).floor() as usize + 1;
    Ok(made.samples(rate, count))
}

/// What the generator can be set to, for a pane or a command to list:
/// every waveform with its settings, the settings every one has, the
/// chords, and the presets.
pub fn listing() -> serde_json::Value {
    use daudio_core::generator::{ALWAYS, CHORDS, PRESETS, WAVES};
    let waves: Vec<_> = WAVES
        .iter()
        .map(|wave| {
            serde_json::json!({
                "wave": wave.name, "about": wave.about, "settings": wave.settings,
                "starts": serde_json::from_str::<serde_json::Value>(wave.starts).unwrap_or_default(),
            })
        })
        .collect();
    let presets: Vec<_> = PRESETS
        .iter()
        .map(|(name, about, written)| {
            serde_json::json!({
                "name": name, "about": about,
                "signal": serde_json::from_str::<serde_json::Value>(written).unwrap_or_default(),
            })
        })
        .collect();
    serde_json::json!({
        "waves": waves,
        "always": ALWAYS,
        "chords": CHORDS.map(|(name, _)| name),
        "presets": presets,
    })
}

/// A stretch of a generator's signal to look at.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Picture {
    /// The settings in a few words.
    pub said: String,
    /// Its levels in a sentence, as a pane or a command shows them.
    pub text: String,
    pub rate: f64,
    pub seconds: f64,
    pub volts: Vec<f64>,
    /// Its largest size either way, and its root mean square about its
    /// mean, over that stretch.
    pub peak: f64,
    pub rms: f64,
    pub mean: f64,
}

/// What the settings make, over a stretch that shows what it is: a few
/// cycles of a periodic waveform, the whole of anything else.
pub fn picture(settings: &Generated) -> Result<Picture, Vec<String>> {
    let made = generator(settings)?;
    let rate = 96_000.0;
    let seconds = match &made.wave {
        Wave::Sine { frequency }
        | Wave::Square { frequency, .. }
        | Wave::Triangle { frequency }
        | Wave::Sawtooth { frequency } => 3.0 / frequency,
        Wave::Burst {
            frequency, cycles, ..
        } => 1.5 * cycles / frequency,
        Wave::Tones(tones) => {
            let lowest = tones.iter().map(|t| t.frequency).fold(f64::MAX, f64::min);
            (3.0 / lowest).max(2e-3)
        }
        Wave::Impulse { at } | Wave::Step { at, .. } => 4.0 * at.max(0.5e-3),
        Wave::White { .. } | Wave::Pink { .. } => 0.05,
        Wave::Sweep { .. } => 0.5,
        Wave::Pluck { .. } => settings.seconds().min(1.0),
    }
    .clamp(1e-4, 1.0);
    // What is drawn need not be what a run could follow: the picture's
    // own rate is high enough for anything that is heard.
    // Whole cycles of a periodic waveform, so that its levels are its own.
    let count = (seconds * rate).round() as usize;
    let volts = made.samples(rate, count);
    let found = daudio_dsp::level::level(&volts);
    let said = settings.said();
    let mut text = format!(
        "{said}: peaks at {}, {} rms",
        eng(found.peak(), "V"),
        eng(found.ac_rms, "V")
    );
    if found.mean.abs() > found.peak() * 1e-3 {
        text.push_str(&format!(" about {}", eng(found.mean, "V")));
    }
    text.push_str(&format!(", over its first {}", eng(seconds, "s")));
    Ok(Picture {
        said,
        text,
        rate,
        seconds,
        peak: found.peak(),
        rms: found.ac_rms,
        mean: found.mean,
        volts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use daudio_dsp::level::level as measured;
    use daudio_dsp::tone::component;

    fn of(written: &str) -> Result<Generator, Vec<String>> {
        generator(&serde_json::from_str(written).unwrap())
    }

    /// A level means the same whatever the waveform: a peak is the
    /// largest the waveform as drawn gets, a root mean square is what a
    /// meter reads. -10 dBV is 316.2 mV rms: a sine of 447.2 mV peak, a
    /// triangle of 547.7 mV. Measured over whole cycles, to two parts in
    /// a thousand; a square to five, since one of 1 kHz made of its
    /// harmonics under 48 kHz is without the 0.8 % of its power that
    /// lies above, and reads 0.4 % low; a second of white noise to one
    /// in a hundred.
    #[test]
    fn a_level_is_the_same_meter_reading_whatever_the_waveform() {
        for wave in ["sine", "triangle", "square", "white", "pink"] {
            let made = of(&format!(
                r#"{{"wave": "{wave}", "frequency": "1kHz", "level": "-10dBV"}}"#
            )
            .replace(
                if wave == "white" || wave == "pink" {
                    r#""frequency": "1kHz", "#
                } else {
                    "~"
                },
                "",
            ))
            .unwrap();
            let rms = measured(&volts(&made, 96e3, 1.0).unwrap()[..96_000]).ac_rms;
            let allowed = match wave {
                "white" => 0.01,
                "square" => 0.005,
                _ => 0.002,
            };
            assert!((rms / 0.316_228 - 1.0).abs() < allowed, "{wave}: {rms}");
        }
        let sine = of(r#"{"wave": "sine", "level": "-10dBV"}"#).unwrap();
        assert!((sine.amplitude - 0.447_214).abs() < 1e-6);
        let sine = of(r#"{"wave": "sine", "level": "-6dBFS", "full_scale": "2V"}"#).unwrap();
        assert!((sine.amplitude - 1.002_374).abs() < 1e-6);
        assert_eq!(
            of(r#"{"wave": "pluck", "note": "E2", "level": "1Vrms"}"#).unwrap_err(),
            [
                "`signal.level` is `1Vrms`, a root mean square, and a `pluck` has no steady \
              level to have one: give its peak, like `100mV` or `-6dBFS`"
            ]
        );
    }

    /// The pairs for intermodulation: SMPTE's is 60 Hz and 7 kHz four to
    /// one, and a level of 100 mV peak is the most they add up to, so
    /// 80 mV and 20 mV; CCIF's is 19 kHz and 20 kHz, 50 mV each. A pulse
    /// is high for its width; a multitone's tones are at their levels
    /// against each other; a note is its frequency.
    #[test]
    fn the_presets_make_what_their_standards_say() {
        let smpte = of(r#"{"wave": "smpte", "level": "100mV"}"#).unwrap();
        let made = volts(&smpte, 96e3, 0.5).unwrap();
        let size = |frequency: f64| component(&made[..48_000], 96e3, frequency).0;
        assert!((size(60.0) - 0.08).abs() < 1e-9 && (size(7000.0) - 0.02).abs() < 1e-9);
        let ccif = of(r#"{"wave": "ccif"}"#).unwrap();
        let made = volts(&ccif, 96e3, 0.5).unwrap();
        let size = |frequency: f64| component(&made[..48_000], 96e3, frequency).0;
        assert!((size(19e3) - 0.05).abs() < 1e-9 && (size(20e3) - 0.05).abs() < 1e-9);

        let pulse = of(r#"{"wave": "pulse", "frequency": "100Hz", "width": "1ms", "level": "1V"}"#)
            .unwrap();
        let made = volts(&pulse, 96e3, 0.1).unwrap();
        let high = made[..9600].iter().filter(|v| **v > 0.0).count();
        assert!((950..=970).contains(&high), "{high}");
        assert_eq!(
            of(r#"{"wave": "pulse", "frequency": "1kHz", "width": "2ms"}"#).unwrap_err(),
            ["`signal.width` is 2.00 ms, and a cycle of 1.00 kHz is only 1.00 ms long"]
        );

        let tones = of(r#"{"wave": "multitone", "level": "300mV", "tones":
            [{"frequency": "100Hz"}, {"frequency": "1kHz", "level": -6.0206}]}"#)
        .unwrap();
        let made = volts(&tones, 48e3, 0.1).unwrap();
        let size = |frequency: f64| component(&made[..4800], 48e3, frequency).0;
        assert!((size(100.0) - 0.2).abs() < 1e-6 && (size(1000.0) - 0.1).abs() < 1e-6);

        let note = of(r#"{"wave": "sine", "note": "A4"}"#).unwrap();
        assert_eq!(note.wave, Wave::Sine { frequency: 440.0 });
    }

    /// A plain sine is written as SPICE's own; anything SPICE has no
    /// word for is given as samples, and refused at a rate too low to
    /// follow it.
    #[test]
    fn a_sine_is_written_as_spices_own_and_the_rest_is_sampled() {
        let sine = of(r#"{"wave": "sine", "frequency": "1kHz", "level": "100mV",
            "offset": "1V", "phase": 90}"#)
        .unwrap();
        assert_eq!(written(&sine).unwrap(), "DC 1e0 SIN(1e0 1e-1 1e3 0 0 9e1)");
        let faded = of(r#"{"wave": "sine", "fade_in": "1ms"}"#).unwrap();
        assert_eq!(written(&faded), None);
        let square = of(r#"{"wave": "square"}"#).unwrap();
        assert_eq!(written(&square), None);
        let ccif = of(r#"{"wave": "ccif"}"#).unwrap();
        assert_eq!(
            volts(&ccif, 48e3, 0.1).unwrap_err(),
            [
                "the signal reaches 20.0 kHz, and at a `rate` of 48.0 kHz that is under four \
              samples to a cycle: give a `rate` of 80.0 kHz or more"
            ]
        );
        // From the first sample to the last: 10 ms at 48 kHz is 481.
        assert_eq!(volts(&square, 48e3, 0.01).unwrap().len(), 481);
    }

    #[test]
    fn a_picture_is_a_few_cycles_with_its_levels() {
        let picture = picture(
            &serde_json::from_str(r#"{"wave": "sine", "frequency": "1kHz", "level": "1Vrms"}"#)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(picture.said, "sine 1kHz 1Vrms");
        assert_eq!(
            picture.text,
            "sine 1kHz 1Vrms: peaks at 1.41 V, 1.00 V rms, over its first 3.00 ms"
        );
        assert!((picture.seconds - 3e-3).abs() < 1e-12);
        assert_eq!(picture.volts.len(), 288);
        assert!((picture.peak - 2f64.sqrt()).abs() < 1e-6);
        assert!((picture.rms - 1.0).abs() < 1e-9);
    }
}
