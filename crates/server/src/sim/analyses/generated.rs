//! What a transient run found with the signal generator at its input:
//! the measure that goes with each waveform.

use daudio_core::generator::Generated;
use daudio_dsp::generator::Wave;
use daudio_dsp::signal::Sweep;
use daudio_dsp::{decibels, response, tone};

use super::super::report::{Column, RunError, Table, db, eng, percent};
use super::{Bench, Part, Waves, levels_report, sine_report};

/// The centres of the third-octave bands from `low` to `high`: thirds
/// of an octave either way of 1 kHz, as far as the two go.
fn thirds(low: f64, high: f64) -> Vec<f64> {
    if !(low > 0.0 && high.is_finite()) {
        return Vec::new();
    }
    let third = |hertz: f64| 3.0 * (hertz / 1000.0).log2();
    // A hair of room, so that a band whose centre is the end is kept.
    let (first, last) = (
        (third(low) - 1e-9).ceil() as i32,
        (third(high) + 1e-9).floor() as i32,
    );
    (first..=last)
        .map(|n| 1000.0 * 2f64.powf(f64::from(n) / 3.0))
        .collect()
}

impl Bench<'_> {
    pub(super) fn generated(
        &self,
        part: &mut Part,
        waves: &Waves,
        settings: &Generated,
    ) -> Result<(), RunError> {
        let made = crate::generator::generator(settings).map_err(RunError::Settings)?;
        let rate = waves.rate;
        let input = waves.input();
        let (name, unit, out) = waves.output();
        let count = out.len();
        match &made.wave {
            Wave::Sine { frequency } => sine_report(part, waves, *frequency),
            Wave::Tones(tones) if matches!(settings.wave.as_str(), "smpte" | "ccif") => {
                let (low, high) = (tones[0].frequency, tones[1].frequency);
                // Whole cycles of what the two repeat at together, from
                // the second half of the run.
                let window = tone::whole_cycles_of(rate, &[low, high], count / 2);
                if window == 0 {
                    part.note(
                        "the run is too short to tell the tones from what they make together: \
                         give a `time` of 0.3 s or more"
                            .to_owned(),
                    );
                    return Ok(());
                }
                let found = tone::two_tone(&out[count - window..], rate, low, high, 4);
                part.summary.push(format!(
                    "at {} and {}: {} and {} peak",
                    eng(low, "Hz"),
                    eng(high, "Hz"),
                    eng(found.low.0, unit),
                    eng(found.high.0, unit)
                ));
                let (figure, said) = if settings.wave == "smpte" {
                    (
                        found.smpte(),
                        format!(
                            "what {} puts to either side of {}, against it",
                            eng(low, "Hz"),
                            eng(high, "Hz")
                        ),
                    )
                } else {
                    (
                        found.difference(),
                        format!(
                            "the difference tone at {}, against the two tones added",
                            eng(high - low, "Hz")
                        ),
                    )
                };
                let which = if settings.wave == "smpte" {
                    "SMPTE"
                } else {
                    "CCIF"
                };
                part.summary.push(format!(
                    "intermodulation ({which}): {} ({}): {said}",
                    percent(figure),
                    db(decibels(figure))
                ));
                if settings.wave == "ccif" {
                    part.summary.push(format!(
                        "third order, at {} and {}: {} ({})",
                        eng(2.0 * low - high, "Hz"),
                        eng(2.0 * high - low, "Hz"),
                        percent(found.third()),
                        db(decibels(found.third()))
                    ));
                }
                part.headline = format!("IMD ({which}) {}", percent(figure));
                // Against the tone each is measured against: the high
                // one for SMPTE, the two added for CCIF.
                let against = if settings.wave == "smpte" {
                    found.high.0
                } else {
                    found.low.0 + found.high.0
                };
                let rows = found
                    .products
                    .iter()
                    .map(|product| {
                        let times = |times: i32, of: &str| match times {
                            0 => String::new(),
                            1 => format!("+{of}"),
                            -1 => format!("-{of}"),
                            times => format!("{times:+}{of}"),
                        };
                        format!(
                            "{}{}",
                            times(product.high_times, "f2"),
                            times(product.low_times, "f1")
                        )
                        .trim_start_matches('+')
                        .to_owned()
                    })
                    .collect();
                part.tables.push(Table {
                    name: "intermodulation".to_owned(),
                    rows,
                    columns: vec![
                        Column::new(
                            "frequency",
                            "Hz",
                            found.products.iter().map(|p| p.frequency).collect(),
                        ),
                        Column::new(
                            "level",
                            "dB",
                            found
                                .products
                                .iter()
                                .map(|p| decibels(p.amplitude / against).max(-200.0))
                                .collect(),
                        ),
                    ],
                });
            }
            Wave::Tones(tones) => {
                let frequencies: Vec<f64> = tones.iter().map(|tone| tone.frequency).collect();
                let mut window = tone::whole_cycles_of(rate, &frequencies, count / 2);
                if window == 0 {
                    window = count / 2;
                    part.note(format!(
                        "the tones do not repeat together within {}, so each is read over a \
                         stretch that is not whole cycles of it, and less exactly",
                        eng(window as f64 / rate, "s")
                    ));
                }
                let size = |samples: &[f64], frequency: f64| {
                    tone::component(&samples[count - window..], rate, frequency).0
                };
                let gains: Vec<f64> = frequencies
                    .iter()
                    .map(|f| decibels(size(out, *f) / size(input, *f)).max(-200.0))
                    .collect();
                let (least, most) = gains
                    .iter()
                    .fold((f64::MAX, f64::MIN), |(l, m), g| (l.min(*g), m.max(*g)));
                part.summary.push(format!(
                    "{} tones from {} to {}: gain from {} to {}",
                    frequencies.len(),
                    eng(frequencies.iter().copied().fold(f64::MAX, f64::min), "Hz"),
                    eng(frequencies.iter().copied().fold(f64::MIN, f64::max), "Hz"),
                    db(least),
                    db(most)
                ));
                part.headline = format!("gain {} to {}", db(least), db(most));
                part.tables.push(Table {
                    name: "tones".to_owned(),
                    rows: Vec::new(),
                    columns: vec![
                        Column::new("frequency", "Hz", frequencies.clone()),
                        Column::new(
                            name,
                            unit,
                            frequencies.iter().map(|f| size(out, *f)).collect(),
                        ),
                        Column::new("gain", "dB", gains),
                    ],
                });
            }
            Wave::Sweep {
                start,
                stop,
                linear: false,
            } if stop > start => {
                let sweep = Sweep {
                    start: *start,
                    stop: *stop,
                    seconds: count as f64 / rate,
                };
                // Nothing is told in the third of an octave at each end.
                let third = 2f64.powf(1.0 / 3.0);
                let frequencies = thirds(start * third, stop / third);
                if frequencies.is_empty() {
                    levels_report(part, waves);
                    return Ok(());
                }
                let found = response::of_sweep(input, out, rate, &sweep, 5, &frequencies);
                self.response_said(part, &frequencies, &found.gain);
                // The phase is of what came out against what the input
                // saw, each read over a twelfth of an octave.
                let phase = response::of_signal(input, out, rate, &frequencies, 1.0 / 12.0).phase;
                part.tables.push(Table {
                    name: "response".to_owned(),
                    rows: Vec::new(),
                    columns: vec![
                        Column::new("frequency", "Hz", frequencies.clone()),
                        Column::new("gain", "dB", found.gain.clone()),
                        Column::new(
                            "phase",
                            "deg",
                            phase.iter().map(|phase| phase.to_degrees()).collect(),
                        ),
                    ],
                });
                // Distortion where the second and the third harmonic are
                // both under where the sweep stops, and from where the
                // sweep stays long enough to tell one harmonic from the
                // next: ten cycles in the time it takes to rise by e.
                let lowest = 10.0 * (stop / start).ln() / sweep.seconds;
                let told: Vec<usize> = (0..frequencies.len())
                    .filter(|n| frequencies[*n] >= lowest && found.harmonics[1][*n].is_some())
                    .collect();
                if told.is_empty() {
                    part.note(format!(
                        "no distortion was read: a harmonic is told only from {} (a longer \
                         `time` reaches lower) to a third of {}, where the sweep stops",
                        eng(lowest, "Hz"),
                        eng(*stop, "Hz")
                    ));
                    return Ok(());
                }
                let of = |order: usize| -> Vec<f64> {
                    told.iter()
                        .map(|n| {
                            decibels(found.harmonics[order - 2][*n].unwrap_or(0.0)).max(-200.0)
                        })
                        .collect()
                };
                // Some of the harmonics together, in percent of the
                // fundamental: the ones that could be told.
                let together = |orders: &[usize]| -> Vec<f64> {
                    told.iter()
                        .map(|n| {
                            orders
                                .iter()
                                .filter_map(|order| found.harmonics[order - 2][*n])
                                .map(|level| level * level)
                                .sum::<f64>()
                                .sqrt()
                                * 100.0
                        })
                        .collect()
                };
                let thd: Vec<f64> = told.iter().map(|n| found.thd(*n).0).collect();
                let worst = told
                    .iter()
                    .zip(&thd)
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map(|(n, thd)| (frequencies[*n], *thd))
                    .unwrap_or((0.0, 0.0));
                part.summary.push(format!(
                    "distortion from {} to {}: THD at most {} ({}), at {}",
                    eng(frequencies[told[0]], "Hz"),
                    eng(frequencies[told[told.len() - 1]], "Hz"),
                    percent(worst.1),
                    db(decibels(worst.1)),
                    eng(worst.0, "Hz")
                ));
                part.summary.push(format!(
                    "the second to the fifth harmonic, each read up to {} where the sweep \
                     stops, and none under {}: a longer `time` reaches lower, a higher \
                     `stop` higher",
                    eng(*stop / third, "Hz"),
                    eng(lowest, "Hz")
                ));
                part.headline = format!("{}, THD at most {}", part.headline, percent(worst.1));
                part.tables.push(Table {
                    name: "distortion".to_owned(),
                    rows: Vec::new(),
                    columns: vec![
                        Column::new(
                            "frequency",
                            "Hz",
                            told.iter().map(|n| frequencies[*n]).collect(),
                        ),
                        Column::new(
                            "input",
                            "V",
                            told.iter()
                                .map(|n| found.fundamental[*n] / 10f64.powf(found.gain[*n] / 20.0))
                                .collect(),
                        ),
                        Column::new(
                            "output",
                            unit,
                            told.iter().map(|n| found.fundamental[*n]).collect(),
                        ),
                        Column::new("thd", "%", thd.iter().map(|thd| thd * 100.0).collect()),
                        Column::new("even", "%", together(&[2, 4])),
                        Column::new("odd", "%", together(&[3, 5])),
                        Column::new("second", "dB", of(2)),
                        Column::new("third", "dB", of(3)),
                    ],
                });
            }
            Wave::Sweep { start, stop, .. } => {
                let (low, high) = (start.min(*stop), start.max(*stop));
                let frequencies = thirds(low * 1.26, high / 1.26);
                self.response_of_signal(part, waves, &frequencies);
            }
            Wave::White { .. } | Wave::Pink { .. } => {
                // Noise holds everything under half its rate; under
                // 50 Hz a short run holds too few cycles to read.
                let frequencies = thirds(50.0, (rate / 4.0).min(20e3));
                self.response_of_signal(part, waves, &frequencies);
                levels_report(part, waves);
            }
            _ => levels_report(part, waves),
        }
        Ok(())
    }

    /// The response from a signal that holds every frequency asked for,
    /// each read over a third of an octave.
    fn response_of_signal(&self, part: &mut Part, waves: &Waves, frequencies: &[f64]) {
        if frequencies.is_empty() {
            levels_report(part, waves);
            return;
        }
        let (_, _, out) = waves.output();
        let found = response::of_signal(waves.input(), out, waves.rate, frequencies, 1.0 / 3.0);
        self.response_said(part, frequencies, &found.gain);
        part.tables.push(Table {
            name: "response".to_owned(),
            rows: Vec::new(),
            columns: vec![
                Column::new("frequency", "Hz", frequencies.to_vec()),
                Column::new("gain", "dB", found.gain),
                Column::new(
                    "phase",
                    "deg",
                    found.phase.iter().map(|p| p.to_degrees()).collect(),
                ),
            ],
        });
    }

    /// A response in a sentence: the gain where it is largest, and how
    /// far it stays within 3 dB of that.
    fn response_said(&self, part: &mut Part, frequencies: &[f64], gain: &[f64]) {
        let Some((at, most)) = frequencies
            .iter()
            .zip(gain)
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(f, g)| (*f, *g))
        else {
            return;
        };
        let within: Vec<f64> = frequencies
            .iter()
            .zip(gain)
            .filter(|(_, gain)| **gain >= most - 3.0)
            .map(|(frequency, _)| *frequency)
            .collect();
        part.summary.push(format!(
            "gain {} at {}; within 3 dB of that from {} to {}, of {} to {} read",
            db(most),
            eng(at, "Hz"),
            eng(within[0], "Hz"),
            eng(within[within.len() - 1], "Hz"),
            eng(frequencies[0], "Hz"),
            eng(frequencies[frequencies.len() - 1], "Hz")
        ));
        part.headline = format!("gain {} at {}", db(most), eng(at, "Hz"));
    }
}
