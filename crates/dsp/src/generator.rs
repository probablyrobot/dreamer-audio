//! A signal generator: the waveforms a bench instrument gives, and a
//! plucked string to stand in for an instrument.
//!
//! One description makes the same samples wherever it is used: as what
//! a simulation's source follows, as the input of a render, as a clip.
//! Nothing here is random: noise takes a seed and is the same each time.
//!
//! Waveforms with edges are made of their harmonics up to half the
//! sample rate and no further, so a square or a sawtooth holds nothing
//! that has folded back from above it.

use std::f64::consts::{PI, TAU};

use crate::fft::{Complex, fft, inverse};
use crate::signal::{Noise, Sweep};

/// One sine of several: its frequency, its size against the generator's
/// amplitude, and its phase in radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub frequency: f64,
    pub level: f64,
    pub phase: f64,
}

/// What the generator makes.
#[derive(Debug, Clone, PartialEq)]
pub enum Wave {
    Sine {
        frequency: f64,
    },
    /// High for `duty` of each cycle (from 0 to 1) and low for the rest.
    /// With a duty other than a half its mean is not nothing.
    Square {
        frequency: f64,
        duty: f64,
    },
    Triangle {
        frequency: f64,
    },
    /// Rising through each cycle and falling back at its end.
    Sawtooth {
        frequency: f64,
    },
    /// White noise, normally spread. The amplitude is its root mean
    /// square, since noise has no peak to speak of.
    White {
        seed: u64,
    },
    /// Noise with as much power in each octave: 3 dB less an octave up.
    /// The amplitude is its root mean square.
    Pink {
        seed: u64,
    },
    /// Sines added together.
    Tones(Vec<Tone>),
    /// A sine rising from `start` to `stop` over the whole length: an
    /// equal time in each octave, or with `linear` in each hertz.
    Sweep {
        start: f64,
        stop: f64,
        linear: bool,
    },
    /// `cycles` of a sine, then silence. Its first and last `edge`
    /// cycles rise and fall smoothly; with none it starts and stops at
    /// once.
    Burst {
        frequency: f64,
        cycles: f64,
        edge: f64,
    },
    /// One sample of the amplitude at a time, and nothing else.
    Impulse {
        at: f64,
    },
    /// From nothing to the amplitude at a time, over `rise` seconds.
    Step {
        at: f64,
        rise: f64,
    },
    /// Strings plucked one after another, `apart` seconds between them:
    /// one string is a note, several a strum. `position` is where along
    /// the string the pickup sits, from 0 (at the bridge) to 0.5 (in the
    /// middle); `decay` is how many seconds a string takes to fall to a
    /// thousandth. The amplitude is the largest sample of the whole.
    Pluck {
        frequencies: Vec<f64>,
        apart: f64,
        position: f64,
        decay: f64,
        seed: u64,
    },
}

/// A waveform at a level, with what is done to the whole of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Generator {
    pub wave: Wave,
    /// The peak of the waveform as it is drawn, in volts; for noise its
    /// root mean square. A square made of a finite number of harmonics
    /// overshoots its edges by a tenth: that is the waveform, not an
    /// error of level.
    pub amplitude: f64,
    /// A steady voltage added to all of it.
    pub offset: f64,
    /// Where in its cycle a periodic waveform starts, in radians.
    pub phase: f64,
    /// Seconds over which it comes in at the start and goes out at the
    /// end. The offset is not faded.
    pub fade_in: f64,
    pub fade_out: f64,
}

impl Generator {
    /// A waveform at an amplitude, with nothing else done to it.
    pub fn new(wave: Wave, amplitude: f64) -> Self {
        Self {
            wave,
            amplitude,
            offset: 0.0,
            phase: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
        }
    }

    /// The peak of the waveform over its root mean square, where the
    /// waveform has one of its own: what turns a level given as a root
    /// mean square into an amplitude. Noise is 1, its amplitude being
    /// its root mean square already. `None` for what has no steady
    /// level: a sweep is a sine at each moment and reads as one; a
    /// burst, an impulse, a step and a string have none.
    pub fn crest(&self) -> Option<f64> {
        match &self.wave {
            Wave::Sine { .. } | Wave::Sweep { .. } => Some(2f64.sqrt()),
            Wave::Square { duty, .. } => {
                // Between -1 and 1 its square is always one.
                let _ = duty;
                Some(1.0)
            }
            Wave::Triangle { .. } | Wave::Sawtooth { .. } => Some(3f64.sqrt()),
            Wave::White { .. } | Wave::Pink { .. } => Some(1.0),
            Wave::Tones(tones) => {
                // Tones of different frequencies add in power; their
                // peaks can at most add in size.
                let power: f64 = tones.iter().map(|tone| tone.level * tone.level / 2.0).sum();
                let most: f64 = tones.iter().map(|tone| tone.level.abs()).sum();
                (power > 0.0).then(|| most / power.sqrt())
            }
            Wave::Burst { .. } | Wave::Impulse { .. } | Wave::Step { .. } | Wave::Pluck { .. } => {
                None
            }
        }
    }

    /// The highest frequency the signal holds on purpose, for choosing a
    /// rate to sample it at; `None` for what fills every rate (noise, an
    /// edge, an impulse).
    pub fn top(&self) -> Option<f64> {
        match &self.wave {
            Wave::Sine { frequency } | Wave::Burst { frequency, .. } => Some(*frequency),
            Wave::Tones(tones) => tones
                .iter()
                .map(|tone| tone.frequency)
                .fold(None, |most: Option<f64>, f| {
                    Some(most.map_or(f, |m| m.max(f)))
                }),
            Wave::Sweep { start, stop, .. } => Some(start.max(*stop)),
            _ => None,
        }
    }

    /// `count` samples at `rate` a second, from the start.
    pub fn samples(&self, rate: f64, count: usize) -> Vec<f64> {
        let seconds = count as f64 / rate;
        let time = |n: usize| n as f64 / rate;
        let mut out: Vec<f64> = match &self.wave {
            Wave::Sine { frequency } => (0..count)
                .map(|n| (TAU * frequency * time(n) + self.phase).sin())
                .collect(),
            Wave::Square { frequency, duty } => {
                let duty = duty.clamp(0.0, 1.0);
                let mean = 2.0 * duty - 1.0;
                let mut out = harmonics(*frequency, rate, count, self.phase, |k| {
                    let k = k as f64;
                    (
                        2.0 / (k * PI) * (1.0 - (TAU * k * duty).cos()),
                        2.0 / (k * PI) * (TAU * k * duty).sin(),
                    )
                });
                for sample in &mut out {
                    *sample += mean;
                }
                out
            }
            Wave::Triangle { frequency } => harmonics(*frequency, rate, count, self.phase, |k| {
                if k % 2 == 0 {
                    return (0.0, 0.0);
                }
                let sign = if (k / 2) % 2 == 0 { 1.0 } else { -1.0 };
                (sign * 8.0 / (PI * PI * (k * k) as f64), 0.0)
            }),
            Wave::Sawtooth { frequency } => harmonics(*frequency, rate, count, self.phase, |k| {
                // Rising through nothing at the start of its cycle, as a
                // sine does, and falling back half way through it.
                let sign = if k % 2 == 1 { 1.0 } else { -1.0 };
                (sign * 2.0 / (PI * k as f64), 0.0)
            }),
            Wave::White { seed } => {
                let mut noise = Noise::new(*seed);
                (0..count).map(|_| noise.gaussian()).collect()
            }
            Wave::Pink { seed } => pink(*seed, count),
            Wave::Tones(tones) => (0..count)
                .map(|n| {
                    tones
                        .iter()
                        .filter(|tone| tone.frequency < rate / 2.0)
                        .map(|tone| {
                            tone.level * (TAU * tone.frequency * time(n) + tone.phase).sin()
                        })
                        .sum()
                })
                .collect(),
            Wave::Sweep {
                start,
                stop,
                linear,
            } => {
                if *linear {
                    (0..count)
                        .map(|n| {
                            let t = time(n);
                            (TAU * (start * t + (stop - start) * t * t / (2.0 * seconds))
                                + self.phase)
                                .sin()
                        })
                        .collect()
                } else {
                    let mut out = Sweep {
                        start: *start,
                        stop: *stop,
                        seconds,
                    }
                    .samples(rate, 0.0);
                    out.resize(count, 0.0);
                    out
                }
            }
            Wave::Burst {
                frequency,
                cycles,
                edge,
            } => {
                let length = cycles / frequency;
                let edge = (edge / frequency).min(length / 2.0);
                (0..count)
                    .map(|n| {
                        let t = time(n);
                        if t >= length {
                            return 0.0;
                        }
                        let near = t.min(length - t);
                        let gain = if edge > 0.0 && near < edge {
                            0.5 - 0.5 * (PI * near / edge).cos()
                        } else {
                            1.0
                        };
                        gain * (TAU * frequency * t + self.phase).sin()
                    })
                    .collect()
            }
            Wave::Impulse { at } => {
                let mut out = vec![0.0; count];
                if let Some(sample) = out.get_mut((at * rate).round() as usize) {
                    *sample = 1.0;
                }
                out
            }
            Wave::Step { at, rise } => (0..count)
                .map(|n| {
                    let t = time(n) - at;
                    if t <= 0.0 {
                        0.0
                    } else if t >= *rise {
                        1.0
                    } else {
                        t / rise
                    }
                })
                .collect(),
            Wave::Pluck {
                frequencies,
                apart,
                position,
                decay,
                seed,
            } => {
                let mut out = vec![0.0; count];
                let mut noise = Noise::new(*seed);
                for (n, frequency) in frequencies.iter().enumerate() {
                    let from = ((n as f64 * apart.max(0.0)) * rate).round() as usize;
                    if from < count {
                        string(
                            &mut out[from..],
                            &mut noise,
                            *frequency,
                            rate,
                            *position,
                            *decay,
                        );
                    }
                }
                let most = out.iter().fold(0.0f64, |most, s| most.max(s.abs()));
                if most > 0.0 {
                    for sample in &mut out {
                        *sample /= most;
                    }
                }
                out
            }
        };
        for (n, sample) in out.iter_mut().enumerate() {
            let t = time(n);
            let mut gain = self.amplitude;
            if self.fade_in > 0.0 && t < self.fade_in {
                gain *= 0.5 - 0.5 * (PI * t / self.fade_in).cos();
            }
            let left = seconds - t;
            if self.fade_out > 0.0 && left < self.fade_out {
                gain *= 0.5 - 0.5 * (PI * left / self.fade_out).cos();
            }
            *sample = *sample * gain + self.offset;
        }
        out
    }
}

/// A periodic waveform as the sum of its harmonics under half the rate.
/// `of(k)` gives the sizes of the sine and the cosine of the `k`th.
fn harmonics(
    frequency: f64,
    rate: f64,
    count: usize,
    phase: f64,
    of: impl Fn(u64) -> (f64, f64),
) -> Vec<f64> {
    let mut out = vec![0.0; count];
    if frequency <= 0.0 {
        return out;
    }
    let most = ((rate / 2.0) / frequency).ceil() as u64;
    for k in 1..most.min(100_000) {
        if k as f64 * frequency >= rate / 2.0 {
            break;
        }
        let (sine, cosine) = of(k);
        if sine == 0.0 && cosine == 0.0 {
            continue;
        }
        let step = TAU * k as f64 * frequency / rate;
        let turned = k as f64 * phase;
        for (n, sample) in out.iter_mut().enumerate() {
            let angle = step * n as f64 + turned;
            *sample += sine * angle.sin() + cosine * angle.cos();
        }
    }
    out
}

/// Pink noise with a root mean square of one: white noise whose spectrum
/// is brought down by the root of the frequency.
fn pink(seed: u64, count: usize) -> Vec<f64> {
    if count == 0 {
        return Vec::new();
    }
    let size = count.max(2).next_power_of_two();
    let mut noise = Noise::new(seed);
    let mut data: Vec<Complex> = (0..size)
        .map(|_| Complex::new(noise.gaussian(), 0.0))
        .collect();
    fft(&mut data);
    data[0] = Complex::ZERO;
    for bin in 1..=size / 2 {
        let by = 1.0 / (bin as f64).sqrt();
        data[bin] = data[bin].scaled(by);
        if bin < size / 2 {
            data[size - bin] = data[size - bin].scaled(by);
        }
    }
    inverse(&mut data);
    let mut out: Vec<f64> = data[..count].iter().map(|value| value.re).collect();
    // A part of the whole has a mean of its own: taken off, so that the
    // level is that of what alternates.
    let mean = out.iter().sum::<f64>() / count as f64;
    for sample in &mut out {
        *sample -= mean;
    }
    let power = out.iter().map(|s| s * s).sum::<f64>() / count as f64;
    if power > 0.0 {
        let by = 1.0 / power.sqrt();
        for sample in &mut out {
            *sample *= by;
        }
    }
    out
}

/// Adds a plucked string to `out`: a burst of noise going round a delay
/// one cycle long, losing a little of its top each time round (Karplus
/// and Strong's string), heard by a pickup part of the way along it.
fn string(
    out: &mut [f64],
    noise: &mut Noise,
    frequency: f64,
    rate: f64,
    position: f64,
    decay: f64,
) {
    if frequency <= 0.0 || frequency >= rate / 2.0 {
        return;
    }
    // The loop's filter, the mean of two samples, is half a sample long.
    let period = rate / frequency - 0.5;
    let whole = period.floor() as usize;
    if whole < 2 {
        return;
    }
    let part = period - whole as f64;
    // Each time round it loses what brings it to a thousandth in `decay`.
    let gain = 10f64.powf(-3.0 / (decay.max(0.01) * frequency));
    let mut line: Vec<f64> = (0..=whole + 1).map(|_| noise.next()).collect();
    let length = line.len();
    // The pickup hears the string and the same wave come back from the
    // bridge: a comb whose notches say where along the string it sits.
    let behind = ((position.clamp(0.0, 0.5) * rate / frequency).round() as usize).max(1);
    let mut heard = vec![0.0; behind];
    let mut at = 0;
    let mut last = 0.0;
    for (n, sample) in out.iter_mut().enumerate() {
        // A delay of `whole + part` samples, between two of them.
        let near = line[(at + length - whole) % length];
        let far = line[(at + length - whole - 1) % length];
        let delayed = near + part * (far - near);
        let next = gain * 0.5 * (delayed + last);
        last = delayed;
        line[at] = next;
        at = (at + 1) % length;
        let slot = n % behind;
        *sample += delayed - heard[slot];
        heard[slot] = delayed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fft::{Window, averaged};
    use crate::level::level;
    use crate::response::of_signal;
    use crate::tone::{component, two_tone};

    const RATE: f64 = 48_000.0;

    fn made(wave: Wave) -> Vec<f64> {
        Generator::new(wave, 1.0).samples(RATE, 48_000)
    }

    /// A square of 1 kHz has the odd harmonics of a square, 4/(kπ), up
    /// to the 23rd, the last under 24 kHz, and nothing anywhere else:
    /// not at the even ones, and not where a harmonic above half the
    /// rate would fold to if it were made by switching between two
    /// values. A second holds whole cycles of all of them, so each
    /// reads to rounding: a millionth is allowed.
    #[test]
    fn a_square_holds_its_odd_harmonics_under_half_the_rate_and_nothing_folded() {
        let square = made(Wave::Square {
            frequency: 1000.0,
            duty: 0.5,
        });
        for k in 1..=23u32 {
            let (size, _) = component(&square, RATE, f64::from(k) * 1000.0);
            let wanted = if k % 2 == 1 {
                4.0 / (f64::from(k) * PI)
            } else {
                0.0
            };
            assert!((size - wanted).abs() < 1e-6, "{k}: {size} and {wanted}");
        }
        // At 1100 Hz the harmonics do not fold onto one another: the
        // 43rd, at 47.3 kHz, would fold to 700 Hz, which is no harmonic.
        // A square made by switching between two values has it there,
        // at about 4/(43π); this one has nothing.
        let ours = made(Wave::Square {
            frequency: 1100.0,
            duty: 0.5,
        });
        let switched: Vec<f64> = (0..48_000)
            .map(|n| (TAU * 1100.0 * f64::from(n) / RATE).sin().signum())
            .collect();
        let (folded, _) = component(&switched, RATE, 700.0);
        assert!(folded > 0.01, "the comparison folds: {folded}");
        let (folded, _) = component(&ours, RATE, 700.0);
        assert!(folded < 1e-9, "{folded}");
        // A quarter of each cycle high: a mean of -1/2, and the second
        // harmonic there, 2/(2π) (1 - cos π) = 2/π in its sine.
        let narrow = made(Wave::Square {
            frequency: 1000.0,
            duty: 0.25,
        });
        assert!((level(&narrow).mean + 0.5).abs() < 1e-9);
        let (second, _) = component(&narrow, RATE, 2000.0);
        assert!((second - 2.0 / PI).abs() < 1e-6, "{second}");
    }

    /// A triangle's odd harmonics fall as the square of their number,
    /// 8/(πk)², and a sawtooth's fall as their number, 2/(πk), all of
    /// them there. Whole cycles in a second: a millionth is allowed.
    #[test]
    fn a_triangle_and_a_sawtooth_hold_their_harmonics() {
        let triangle = made(Wave::Triangle { frequency: 500.0 });
        let sawtooth = made(Wave::Sawtooth { frequency: 500.0 });
        for k in 1..=9u32 {
            let at = f64::from(k) * 500.0;
            let (size, _) = component(&triangle, RATE, at);
            let wanted = if k % 2 == 1 {
                8.0 / (PI * f64::from(k)).powi(2)
            } else {
                0.0
            };
            assert!((size - wanted).abs() < 1e-6, "triangle {k}: {size}");
            let (size, _) = component(&sawtooth, RATE, at);
            assert!(
                (size - 2.0 / (PI * f64::from(k))).abs() < 1e-6,
                "sawtooth {k}: {size}"
            );
        }
        // Both start at nothing and rise, as a sine does; the sawtooth
        // goes on rising to the middle of its 96 samples and is then
        // below nothing, rising again.
        assert!(triangle[0].abs() < 1e-9 && triangle[12] > 0.4);
        assert!(sawtooth[0].abs() < 1e-9);
        assert!(sawtooth[40] > sawtooth[20] && sawtooth[20] > sawtooth[2]);
        assert!(sawtooth[60] < -0.5 && sawtooth[90] > sawtooth[60]);
        // Their peaks over their root mean squares are the root of three
        // (the sawtooth's is rounded off by ending its harmonics, and
        // overshoots: within a tenth).
        let crest = level(&triangle).crest();
        assert!((crest - 3f64.sqrt()).abs() < 0.02, "{crest}");
        assert!((level(&sawtooth).ac_rms - 1.0 / 3f64.sqrt()).abs() < 0.01);
    }

    /// White noise has the root mean square asked for and as much in
    /// every band of the same width; pink noise has as much in every
    /// octave, so each octave up is 3.01 dB down in density. Four
    /// seconds averaged over blocks of 4096 leave each octave's level
    /// uncertain by a few tenths of a decibel: half a decibel is
    /// allowed. The same seed gives the same noise, another seed other
    /// noise.
    #[test]
    fn white_noise_is_flat_and_pink_noise_falls_three_decibels_an_octave() {
        let count = 4 * 48_000;
        let noise = |wave: Wave| Generator::new(wave, 0.5).samples(RATE, count);
        let white = noise(Wave::White { seed: 7 });
        let pink = noise(Wave::Pink { seed: 7 });
        assert!((level(&white).ac_rms - 0.5).abs() < 0.005);
        assert!((level(&pink).ac_rms - 0.5).abs() < 1e-9);
        assert_eq!(white, noise(Wave::White { seed: 7 }));
        assert_ne!(pink, noise(Wave::Pink { seed: 8 }));

        let octaves = [125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];
        let in_octaves = |samples: &[f64]| -> Vec<f64> {
            let spectrum = averaged(samples, RATE, 4096, Window::Hann);
            octaves
                .iter()
                .map(|centre| {
                    let (low, high) = (centre / 2f64.sqrt(), centre * 2f64.sqrt());
                    20.0 * spectrum.rms_between(low, high).log10()
                })
                .collect()
        };
        let (white, pink) = (in_octaves(&white), in_octaves(&pink));
        for pair in pink.windows(2) {
            assert!((pair[1] - pair[0]).abs() < 0.5, "pink: {pink:?}");
        }
        // White has twice the power in an octave twice as wide.
        for pair in white.windows(2) {
            assert!((pair[1] - pair[0] - 3.01).abs() < 0.5, "white: {white:?}");
        }
    }

    /// The two usual pairs for intermodulation are what their standards
    /// say: 60 Hz with 7 kHz at a quarter of its size, and 19 kHz with
    /// 20 kHz at the same size; and with nothing between the generator
    /// and the measure, they have made nothing together. Whole cycles
    /// in a second: under a millionth of the tones.
    #[test]
    fn the_two_tone_pairs_are_at_their_levels_and_make_nothing_by_themselves() {
        let tone = |frequency, level| Tone {
            frequency,
            level,
            phase: 0.0,
        };
        let smpte = made(Wave::Tones(vec![tone(60.0, 1.0), tone(7000.0, 0.25)]));
        let found = two_tone(&smpte, RATE, 60.0, 7000.0, 3);
        assert!((found.low.0 - 1.0).abs() < 1e-9 && (found.high.0 - 0.25).abs() < 1e-9);
        assert!(found.smpte() < 1e-6, "{}", found.smpte());
        let ccif = made(Wave::Tones(vec![tone(19_000.0, 0.5), tone(20_000.0, 0.5)]));
        let found = two_tone(&ccif, RATE, 19_000.0, 20_000.0, 3);
        assert!((found.low.0 - 0.5).abs() < 1e-9 && (found.high.0 - 0.5).abs() < 1e-9);
        assert!(found.difference() < 1e-6);
        // The crest of the first pair: 1.25 over the root of
        // (1 + 1/16)/2.
        let crest = Generator::new(Wave::Tones(vec![tone(60.0, 1.0), tone(7000.0, 0.25)]), 1.0)
            .crest()
            .unwrap();
        assert!((crest - 1.25 / (1.0625f64 / 2.0).sqrt()).abs() < 1e-12);
    }

    /// A sweep through a wire gives back a flat response: read against
    /// itself it is 0 dB and no phase from 30 Hz to 15 kHz, to a
    /// millionth of a decibel, for both the kinds. And it is at the
    /// frequency it should be: a logarithmic one from 20 Hz to 20 kHz
    /// is at 632 Hz half way, the linear one at 10.01 kHz.
    #[test]
    fn a_sweep_through_a_wire_gives_back_a_flat_response() {
        let frequencies = [30.0, 100.0, 1000.0, 5000.0, 15_000.0];
        for linear in [false, true] {
            let sweep = Generator {
                fade_in: 0.01,
                fade_out: 0.01,
                ..Generator::new(
                    Wave::Sweep {
                        start: 20.0,
                        stop: 20_000.0,
                        linear,
                    },
                    0.3,
                )
            }
            .samples(RATE, 2 * 48_000);
            let found = of_signal(&sweep, &sweep, RATE, &frequencies, 1.0 / 12.0);
            for (gain, phase) in found.gain.iter().zip(&found.phase) {
                assert!(
                    gain.abs() < 1e-6 && phase.abs() < 1e-6,
                    "{linear}: {found:?}"
                );
            }
            // Where it is half way: by the spacing of its crossings.
            let middle = &sweep[47_000..49_000];
            let crossings = middle
                .windows(2)
                .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
                .count() as f64;
            let frequency = crossings / (2000.0 / RATE);
            let wanted = if linear { 10_010.0 } else { 632.5 };
            assert!(
                (frequency / wanted - 1.0).abs() < 0.05,
                "{linear}: {frequency}"
            );
            let most = sweep.iter().fold(0.0f64, |most, s| most.max(s.abs()));
            assert!(most <= 0.3 + 1e-12 && most > 0.29, "{most}");
        }
    }

    /// A burst is its cycles and then silence, with edges that rise and
    /// fall; an impulse is one sample; a step rises in its time; an
    /// offset is added to all of it and a fade is not applied to it.
    #[test]
    fn a_burst_an_impulse_a_step_an_offset_and_fades() {
        let burst = made(Wave::Burst {
            frequency: 1000.0,
            cycles: 10.0,
            edge: 2.0,
        });
        // Ten cycles are 480 samples.
        assert!(burst[480..].iter().all(|sample| *sample == 0.0));
        let peak = |samples: &[f64]| samples.iter().fold(0.0f64, |m, s| m.max(s.abs()));
        assert!(peak(&burst[..24]) < 0.2 && (peak(&burst[200..280]) - 1.0).abs() < 1e-9);
        assert!(peak(&burst[456..480]) < 0.2);

        let impulse = made(Wave::Impulse { at: 0.001 });
        assert_eq!(impulse.iter().filter(|s| **s != 0.0).count(), 1);
        assert_eq!(impulse[48], 1.0);

        let step = Generator {
            offset: -1.0,
            ..Generator::new(
                Wave::Step {
                    at: 0.01,
                    rise: 0.001,
                },
                2.0,
            )
        }
        .samples(RATE, 4800);
        assert_eq!((step[0], step[480]), (-1.0, -1.0));
        assert!((step[504] - 0.0).abs() < 1e-9, "{}", step[504]);
        assert_eq!(step[600], 1.0);

        let faded = Generator {
            offset: 0.25,
            fade_in: 0.01,
            fade_out: 0.02,
            phase: PI / 2.0,
            ..Generator::new(Wave::Sine { frequency: 100.0 }, 1.0)
        }
        .samples(RATE, 4800);
        // A cosine by its phase, but faded in from the offset alone.
        assert!((faded[0] - 0.25).abs() < 1e-12);
        assert!((faded[480] - 1.25).abs() < 1e-9, "{}", faded[480]);
        assert!((faded[4799] - 0.25).abs() < 1e-3);
    }

    /// A plucked string sounds at its note: its largest component in a
    /// second is the one at its frequency, to within a fiftieth of a
    /// semitone of 110 Hz and of 329.63 Hz, found by looking a little
    /// to each side; it dies away, at the rate asked for; a pickup in
    /// the middle of the string hears no second harmonic; and several
    /// strings come in one after another.
    #[test]
    fn a_plucked_string_sounds_at_its_note_and_dies_away() {
        let pluck = |frequencies: &[f64], position, decay| {
            Generator::new(
                Wave::Pluck {
                    frequencies: frequencies.to_vec(),
                    apart: 0.05,
                    position,
                    decay,
                    seed: 3,
                },
                0.2,
            )
            .samples(RATE, 48_000)
        };
        for note in [110.0, 329.63] {
            let string = pluck(&[note], 0.2, 2.0);
            let at = |frequency: f64| component(&string[..24_000], RATE, frequency).0;
            let cents = |cents: f64| note * 2f64.powf(cents / 1200.0);
            assert!(
                at(note) > at(cents(8.0)) && at(note) > at(cents(-8.0)),
                "{note}"
            );
            // The largest sample is the amplitude.
            let most = string.iter().fold(0.0f64, |m, s| m.max(s.abs()));
            assert!((most - 0.2).abs() < 1e-12);
            // Falling to a thousandth in 2 s is 60 dB in two: its
            // fundamental over the fifth of a second about 0.9 s is
            // 24 dB under the same about 0.1 s. The harmonics above it
            // go sooner, as on a string. Within 2 dB.
            let part = |from: usize| component(&string[from..from + 9600], RATE, note).0;
            let fell = 20.0 * (part(0) / part(38_400)).log10();
            assert!((fell - 24.0).abs() < 2.0, "{note}: {fell}");
        }
        let middle = pluck(&[110.0], 0.5, 2.0);
        let bridge = pluck(&[110.0], 0.1, 2.0);
        let second = |samples: &[f64]| {
            component(&samples[..24_000], RATE, 220.0).0
                / component(&samples[..24_000], RATE, 110.0).0
        };
        assert!(second(&middle) < 0.2 * second(&bridge));
        // Three strings 50 ms apart: silence, then one, then more.
        let strum = pluck(&[110.0, 164.81, 220.0], 0.2, 2.0);
        assert!(strum[..10].iter().any(|s| *s != 0.0));
        let third = component(&strum[..2400], RATE, 220.0).0;
        let later = component(&strum[4800..7200], RATE, 220.0).0;
        // The first string's second harmonic is there from the start:
        // the third string more than doubles what is at its note.
        assert!(later > 2.0 * third, "{third} then {later}");
    }
}
