//! One frequency in a signal, and its harmonics.

use std::f64::consts::TAU;

/// The amplitude (peak) and phase (radians, of a cosine) of one frequency
/// in evenly spaced samples. It is exact when the samples span a whole
/// number of the frequency's cycles and hold nothing between its
/// harmonics.
pub fn component(samples: &[f64], rate: f64, frequency: f64) -> (f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0);
    }
    let step = TAU * frequency / rate;
    let (mut real, mut imaginary) = (0.0, 0.0);
    for (n, sample) in samples.iter().enumerate() {
        let angle = step * n as f64;
        real += sample * angle.cos();
        imaginary -= sample * angle.sin();
    }
    let scale = 2.0 / samples.len() as f64;
    (
        (real * scale).hypot(imaginary * scale),
        imaginary.atan2(real),
    )
}

/// The mean of evenly spaced samples and, of each of `frequencies`, the
/// amplitude (peak) and phase (radians, of a cosine), found together as
/// the least squares fit of all of them at once. Where [`component`]
/// takes each frequency by itself and is exact only over whole cycles, a
/// fit is exact for a signal made of these frequencies whatever stretch
/// of it the samples are: a cycle need not be a whole number of samples.
/// `None` when the samples do not tell the frequencies apart (too few
/// of them, or two frequencies the same).
pub fn fitted(samples: &[f64], rate: f64, frequencies: &[f64]) -> Option<(f64, Vec<(f64, f64)>)> {
    let size = 1 + 2 * frequencies.len();
    if samples.len() < size {
        return None;
    }
    // The normal equations: what each pair of the mean, the cosines and
    // the sines have in common over the samples, and each with the
    // signal.
    let mut matrix = vec![0.0_f64; size * size];
    let mut right = vec![0.0_f64; size];
    let mut basis = vec![1.0_f64; size];
    let steps: Vec<f64> = frequencies.iter().map(|f| TAU * f / rate).collect();
    for (n, sample) in samples.iter().enumerate() {
        for (index, step) in steps.iter().enumerate() {
            let (sin, cos) = (step * n as f64).sin_cos();
            basis[1 + 2 * index] = cos;
            basis[2 + 2 * index] = sin;
        }
        for row in 0..size {
            right[row] += basis[row] * sample;
            for column in row..size {
                matrix[row * size + column] += basis[row] * basis[column];
            }
        }
    }
    for row in 0..size {
        for column in 0..row {
            matrix[row * size + column] = matrix[column * size + row];
        }
    }
    // Solved by elimination, the largest of a column first.
    let scale = samples.len() as f64;
    for at in 0..size {
        let pivot = (at..size)
            .max_by(|a, b| {
                matrix[a * size + at]
                    .abs()
                    .total_cmp(&matrix[b * size + at].abs())
            })
            .unwrap_or(at);
        if matrix[pivot * size + at].abs() < 1e-9 * scale {
            return None;
        }
        if pivot != at {
            for column in 0..size {
                matrix.swap(at * size + column, pivot * size + column);
            }
            right.swap(at, pivot);
        }
        for row in at + 1..size {
            let by = matrix[row * size + at] / matrix[at * size + at];
            if by != 0.0 {
                for column in at..size {
                    matrix[row * size + column] -= by * matrix[at * size + column];
                }
                right[row] -= by * right[at];
            }
        }
    }
    for at in (0..size).rev() {
        let known: f64 = (at + 1..size)
            .map(|column| matrix[at * size + column] * right[column])
            .sum();
        right[at] = (right[at] - known) / matrix[at * size + at];
    }
    let tones = (0..frequencies.len())
        .map(|index| {
            // a·cos(x + p) is a·cos(p)·cos(x) − a·sin(p)·sin(x).
            let (cos, sin) = (right[1 + 2 * index], right[2 + 2 * index]);
            (cos.hypot(sin), (-sin).atan2(cos))
        })
        .collect();
    Some((right[0], tones))
}

/// How many samples at the end of a block span the most whole cycles of
/// `frequency` that fit in `longest` samples. Zero if not one fits.
pub fn whole_cycles(rate: f64, frequency: f64, longest: usize) -> usize {
    let cycle = rate / frequency;
    let cycles = (longest as f64 / cycle).floor();
    (cycles * cycle).round() as usize
}

/// How far apart two cycles may be and still be the same cycle, as a
/// share of the cycle.
pub const REPEATS_WITHIN: f64 = 0.02;

/// How often a signal repeats, where it does: the mean of the times
/// from one rising through the middle of its swing to the next, each
/// found between two samples. Nothing where it rises through fewer than
/// four times, or where one cycle is more than `REPEATS_WITHIN` of
/// the mean from it: something that is still starting, or settling, or
/// noise, does not repeat. A rise counts once it has been a quarter of
/// the swing under the middle, so that a ripple on the way is not a
/// cycle.
pub fn repeats(samples: &[f64], rate: f64) -> Option<f64> {
    let (lowest, highest) = samples
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
            (low.min(*value), high.max(*value))
        });
    let swing = highest - lowest;
    if swing.is_nan() || swing <= 0.0 || swing.is_infinite() {
        return None;
    }
    let (middle, under) = (lowest + swing / 2.0, lowest + swing / 4.0);
    let mut rises = Vec::new();
    let mut armed = false;
    for (at, pair) in samples.windows(2).enumerate() {
        if pair[0] < under {
            armed = true;
        }
        if armed && pair[0] < middle && pair[1] >= middle {
            rises.push(at as f64 + (middle - pair[0]) / (pair[1] - pair[0]));
            armed = false;
        }
    }
    if rises.len() < 4 {
        return None;
    }
    let cycles = (rises.len() - 1) as f64;
    let mean = (rises[rises.len() - 1] - rises[0]) / cycles;
    rises
        .windows(2)
        .all(|pair| ((pair[1] - pair[0]) - mean).abs() <= REPEATS_WITHIN * mean)
        .then(|| rate / mean)
}

/// A tone and what the circuit added to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Harmonics {
    /// The amplitude (peak) of the fundamental.
    pub fundamental: f64,
    /// The amplitudes of the second harmonic, the third, and so on, as
    /// far as half the sampling rate allows.
    pub harmonics: Vec<f64>,
}

impl Harmonics {
    /// The harmonics together against the fundamental, as a ratio.
    pub fn thd(&self) -> f64 {
        if self.fundamental == 0.0 {
            return 0.0;
        }
        self.harmonics.iter().map(|h| h * h).sum::<f64>().sqrt() / self.fundamental
    }

    /// The amplitude of the harmonic of an order: 2 for the second. None
    /// for one that was not measured.
    pub fn order(&self, order: usize) -> Option<f64> {
        self.harmonics.get(order.checked_sub(2)?).copied()
    }

    /// The level of a harmonic against the fundamental, in decibels.
    pub fn level(&self, order: usize) -> Option<f64> {
        let amplitude = self.order(order)?;
        (self.fundamental > 0.0).then(|| crate::decibels(amplitude / self.fundamental))
    }

    fn together(&self, even: bool) -> f64 {
        if self.fundamental == 0.0 {
            return 0.0;
        }
        self.harmonics
            .iter()
            .enumerate()
            .filter(|(index, _)| (index % 2 == 0) == even)
            .map(|(_, h)| h * h)
            .sum::<f64>()
            .sqrt()
            / self.fundamental
    }

    /// The second, fourth and so on together against the fundamental, as
    /// a ratio: what an asymmetry adds, and an ear takes for warmth.
    pub fn even(&self) -> f64 {
        self.together(true)
    }

    /// The third, fifth and so on together against the fundamental: what
    /// symmetrical clipping adds.
    pub fn odd(&self) -> f64 {
        self.together(false)
    }
}

/// A tone measured in a run: its harmonics, and its distortion and noise.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    /// How many samples, at the end of the run, it was measured over.
    pub samples: usize,
    pub harmonics: Harmonics,
    /// See [`thd_and_noise`].
    pub thd_and_noise: f64,
}

/// A tone of a known frequency measured as the workbench measures one:
/// over the most whole cycles that fit in the second half of the run, so
/// that what its start stirred up has had time to settle. None for a run
/// shorter than two cycles.
pub fn measure(samples: &[f64], rate: f64, frequency: f64, orders: usize) -> Option<Measured> {
    let window = whole_cycles(rate, frequency, samples.len() / 2);
    if window == 0 || !frequency.is_finite() || frequency <= 0.0 {
        return None;
    }
    let block = &samples[samples.len() - window..];
    Some(Measured {
        samples: window,
        harmonics: harmonics(block, rate, frequency, orders),
        thd_and_noise: thd_and_noise(block, rate, frequency),
    })
}

/// Everything in a signal that is not its tone or its mean, against the
/// tone, as a ratio of root mean squares: distortion and noise together.
/// The samples should span whole cycles (see [`whole_cycles`]); the tone
/// is taken out by fitting it, so nothing else needs to sit on a bin.
pub fn thd_and_noise(samples: &[f64], rate: f64, frequency: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    // The tone and the mean are fitted together, so that a stretch that
    // is not quite whole cycles leaves nothing of the tone behind.
    let (mean, amplitude, phase) = match fitted(samples, rate, &[frequency]) {
        Some((mean, tones)) => (mean, tones[0].0, tones[0].1),
        None => {
            let (amplitude, phase) = component(samples, rate, frequency);
            let mean = samples.iter().sum::<f64>() / samples.len() as f64;
            (mean, amplitude, phase)
        }
    };
    if amplitude == 0.0 {
        return 0.0;
    }
    let step = TAU * frequency / rate;
    let left: f64 = samples
        .iter()
        .enumerate()
        .map(|(n, sample)| {
            let rest = sample - mean - amplitude * (step * n as f64 + phase).cos();
            rest * rest
        })
        .sum();
    (left / samples.len() as f64).sqrt() / (amplitude / 2f64.sqrt())
}

/// How many samples at the end of a block span the most whole cycles of
/// every one of `frequencies` that fit in `longest` samples: whole
/// periods of what they repeat at together. The frequencies are taken to
/// the nearest thousandth of a hertz. Zero if not one fits.
pub fn whole_cycles_of(rate: f64, frequencies: &[f64], longest: usize) -> usize {
    let common = frequencies
        .iter()
        .map(|frequency| (frequency * 1000.0).round() as u64)
        .fold(0, |a, b| {
            let (mut a, mut b) = (a, b);
            while b != 0 {
                (a, b) = (b, a % b);
            }
            a
        });
    if common == 0 {
        return 0;
    }
    whole_cycles(rate, common as f64 / 1000.0, longest)
}

/// Something two tones made together in a circuit: `low_times` of the
/// lower plus `high_times` of the higher.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Product {
    pub low_times: i32,
    pub high_times: i32,
    pub frequency: f64,
    /// Its amplitude (peak).
    pub amplitude: f64,
}

impl Product {
    /// How many times the tones were multiplied to make it: 2 for the
    /// difference, 3 for twice one less the other.
    pub fn order(&self) -> u32 {
        self.low_times.unsigned_abs() + self.high_times.unsigned_abs()
    }
}

/// Two tones and what a circuit made of them together.
#[derive(Debug, Clone, PartialEq)]
pub struct TwoTone {
    /// The amplitude (peak) and frequency of the lower tone.
    pub low: (f64, f64),
    pub high: (f64, f64),
    /// What they made that is neither tone nor a harmonic of one, up to
    /// the order asked for and under half the rate, lowest first.
    pub products: Vec<Product>,
}

impl TwoTone {
    fn sum_where(&self, wanted: impl Fn(&Product) -> bool) -> f64 {
        self.products
            .iter()
            .filter(|product| wanted(product))
            .map(|product| product.amplitude * product.amplitude)
            .sum::<f64>()
            .sqrt()
    }

    /// Everything they made together against the two tones together, as
    /// a ratio of root mean squares.
    pub fn total(&self) -> f64 {
        let tones = self.low.0.hypot(self.high.0);
        if tones == 0.0 {
            return 0.0;
        }
        self.sum_where(|_| true) / tones
    }

    /// As SMPTE measures it, with a low tone four times a high one (60 Hz
    /// and 7 kHz): the sidebands the low tone puts on the high one, a
    /// multiple of the low tone to either side, against the high tone.
    pub fn smpte(&self) -> f64 {
        if self.high.0 == 0.0 {
            return 0.0;
        }
        self.sum_where(|product| product.high_times == 1 && product.low_times != 0) / self.high.0
    }

    /// The difference tone, as CCIF measures it with two close high tones
    /// (19 and 20 kHz): what there is at the higher less the lower,
    /// against the two tones' amplitudes added.
    pub fn difference(&self) -> f64 {
        let tones = self.low.0 + self.high.0;
        if tones == 0.0 {
            return 0.0;
        }
        self.sum_where(|product| product.low_times == -1 && product.high_times == 1) / tones
    }

    /// The third-order products beside the tones, twice one less the
    /// other, added and against the two tones' amplitudes added.
    pub fn third(&self) -> f64 {
        let tones = self.low.0 + self.high.0;
        if tones == 0.0 {
            return 0.0;
        }
        self.products
            .iter()
            .filter(|product| matches!((product.low_times, product.high_times), (2, -1) | (-1, 2)))
            .map(|product| product.amplitude)
            .sum::<f64>()
            / tones
    }
}

/// Two tones in a signal and what they made together, up to products of
/// `order` (3 gives the difference, the sum, and twice one plus or less
/// the other). The samples should span whole cycles of both (see
/// [`whole_cycles_of`]).
pub fn two_tone(samples: &[f64], rate: f64, first: f64, second: f64, order: u32) -> TwoTone {
    let (low, high) = (first.min(second), first.max(second));
    let amplitude = |frequency: f64| component(samples, rate, frequency).0;
    let reach = i32::try_from(order).unwrap_or(i32::MAX);
    let mut products = Vec::new();
    for high_times in -reach..=reach {
        for low_times in -reach..=reach {
            // Both tones in it, or it is a harmonic of one.
            if low_times == 0 || high_times == 0 {
                continue;
            }
            if low_times.unsigned_abs() + high_times.unsigned_abs() > order {
                continue;
            }
            let frequency = f64::from(low_times) * low + f64::from(high_times) * high;
            if frequency <= 0.0 || frequency >= rate / 2.0 {
                continue;
            }
            products.push(Product {
                low_times,
                high_times,
                frequency,
                amplitude: amplitude(frequency),
            });
        }
    }
    products.sort_by(|a, b| a.frequency.total_cmp(&b.frequency));
    TwoTone {
        low: (amplitude(low), low),
        high: (amplitude(high), high),
        products,
    }
}

/// The fundamental and up to `orders - 1` harmonics of it in samples that
/// span about a whole number of its cycles (see [`whole_cycles`]). They
/// are fitted together ([`fitted`]), so a cycle that is no whole number
/// of samples, where no stretch is whole cycles exactly, puts nothing of
/// the fundamental among the harmonics.
pub fn harmonics(samples: &[f64], rate: f64, frequency: f64, orders: usize) -> Harmonics {
    let frequencies: Vec<f64> = (1..=orders.max(1))
        .map(|order| frequency * order as f64)
        .take_while(|harmonic| *harmonic < rate / 2.0 || *harmonic == frequency)
        .collect();
    if let Some((_, tones)) = fitted(samples, rate, &frequencies) {
        return Harmonics {
            fundamental: tones[0].0,
            harmonics: tones[1..].iter().map(|tone| tone.0).collect(),
        };
    }
    let amplitude = |order: usize| component(samples, rate, frequency * order as f64).0;
    Harmonics {
        fundamental: amplitude(1),
        harmonics: (2..=orders)
            .take_while(|order| frequency * (*order as f64) < rate / 2.0)
            .map(amplitude)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square wave of 1234.5 Hz with a ripple on each top repeats at
    /// 1234.5 Hz, read between samples; one whose cycles grow longer does
    /// not repeat, and neither does what settles.
    #[test]
    fn what_repeats_is_found_between_samples_and_what_does_not_is_not() {
        let rate = 96_000.0;
        let hertz = 1234.5;
        let square: Vec<f64> = (0..9600)
            .map(|n| {
                let turns = n as f64 / rate * hertz;
                let top = if turns.fract() < 0.5 { 1.0 } else { -1.0 };
                // Edges a few samples long, as a circuit makes them.
                let edge = (turns.fract().min((turns.fract() - 0.5).abs()) * 400.0).min(1.0);
                top * edge + 0.1 * (turns * 12.0 * std::f64::consts::TAU).sin()
            })
            .collect();
        let found = repeats(&square, rate).unwrap();
        assert!((found - hertz).abs() < 0.001 * hertz, "{found}");
        let sliding: Vec<f64> = (0..9600)
            .map(|n| {
                let seconds = n as f64 / rate;
                (std::f64::consts::TAU * (500.0 * seconds + 4000.0 * seconds * seconds)).sin()
            })
            .collect();
        assert_eq!(repeats(&sliding, rate), None);
        let settling: Vec<f64> = (0..9600).map(|n| (-(n as f64) / 500.0).exp()).collect();
        assert_eq!(repeats(&settling, rate), None);
        assert_eq!(repeats(&[0.0; 64], rate), None);
    }

    /// 96 kHz is not a whole number of samples to a cycle of 440 Hz
    /// (218.18), and no four cycles end on a sample. Measured by
    /// projection, a pure tone then showed harmonics it does not have,
    /// about 70 dB under it: the floor of anything measured at such a
    /// frequency. Fitted, it has none, and a harmonic it does have is
    /// read as made.
    #[test]
    fn a_tone_whose_cycle_is_no_whole_number_of_samples_has_no_floor() {
        let rate = 96_000.0;
        for (frequency, count) in [(440.0, 1920), (440.0, 4800), (1234.5, 3000), (82.41, 9600)] {
            let pure: Vec<f64> = (0..count)
                .map(|n| 0.2 + (TAU * frequency * n as f64 / rate + 0.4).cos())
                .collect();
            let measured = measure(&pure, rate, frequency, 9).unwrap();
            let what = format!("{frequency} Hz over {count} samples");
            assert!(
                (measured.harmonics.fundamental - 1.0).abs() < 1e-9,
                "{what}: {}",
                measured.harmonics.fundamental
            );
            // Under -200 dB: nothing but rounding.
            assert!(
                measured.harmonics.thd() < 1e-10,
                "{what}: {:e}",
                measured.harmonics.thd()
            );
            assert!(
                measured.thd_and_noise < 1e-10,
                "{what}: {:e}",
                measured.thd_and_noise
            );

            // With a second harmonic 80 dB down and a third 100 dB down,
            // under where the floor was.
            let bent: Vec<f64> = (0..count)
                .map(|n| {
                    let turn = TAU * frequency * n as f64 / rate;
                    turn.cos() + 1e-4 * (2.0 * turn + 1.0).cos() + 1e-5 * (3.0 * turn).sin()
                })
                .collect();
            let measured = measure(&bent, rate, frequency, 9).unwrap();
            let second = measured.harmonics.order(2).unwrap();
            let third = measured.harmonics.order(3).unwrap();
            assert!((second - 1e-4).abs() < 1e-10, "{what}: {second:e}");
            assert!((third - 1e-5).abs() < 1e-10, "{what}: {third:e}");
            // What is left beside the tone is the two harmonics, over a
            // stretch that is not quite whole cycles of them: their root
            // mean square there is within a thousandth of its long
            // run's (a third of a sample in some nine hundred).
            let both = (1e-4_f64.powi(2) + 1e-5_f64.powi(2)).sqrt();
            assert!(
                (measured.thd_and_noise - both).abs() < 1e-3 * both,
                "{what}: {:e}",
                measured.thd_and_noise
            );
        }
    }

    #[test]
    fn a_tone_with_known_harmonics_measures_as_made() {
        let rate = 96_000.0;
        let signal = |n: usize| {
            let t = n as f64 / rate;
            0.3 + (TAU * 1000.0 * t).cos()
                + 0.01 * (TAU * 2000.0 * t + 1.0).cos()
                + 0.002 * (TAU * 3000.0 * t).sin()
        };
        let all: Vec<f64> = (0..2000).map(signal).collect();
        let window = whole_cycles(rate, 1000.0, all.len());
        assert_eq!(window, 1920);
        let found = harmonics(&all[all.len() - window..], rate, 1000.0, 5);
        assert!((found.fundamental - 1.0).abs() < 1e-12);
        assert!((found.harmonics[0] - 0.01).abs() < 1e-12);
        assert!((found.harmonics[1] - 0.002).abs() < 1e-12);
        assert!(found.harmonics[2].abs() < 1e-12);
        assert_eq!(found.harmonics.len(), 4);
        assert!((found.thd() - (0.01f64.powi(2) + 0.002f64.powi(2)).sqrt()).abs() < 1e-12);
        let (amplitude, phase) = component(&all[..window], rate, 2000.0);
        assert!((amplitude - 0.01).abs() < 1e-12 && (phase - 1.0).abs() < 1e-9);
    }

    #[test]
    fn even_and_odd_harmonics_are_told_apart() {
        let rate = 96_000.0;
        // A second of 1 %, a third of 0.5 %, a fourth of 0.2 %, a fifth of
        // 0.1 %.
        let made = [0.01, 0.005, 0.002, 0.001];
        let samples: Vec<f64> = (0..9600)
            .map(|n| {
                let turn = TAU * 1000.0 * f64::from(n) / rate;
                turn.sin()
                    + made
                        .iter()
                        .zip(2..)
                        .map(|(amplitude, order)| amplitude * (turn * f64::from(order)).cos())
                        .sum::<f64>()
            })
            .collect();
        let found = harmonics(&samples, rate, 1000.0, 9);
        assert!((found.even() - 0.01f64.hypot(0.002)).abs() < 1e-12);
        assert!((found.odd() - 0.005f64.hypot(0.001)).abs() < 1e-12);
        assert!((found.thd() - found.even().hypot(found.odd())).abs() < 1e-12);
        assert!((found.level(2).unwrap() + 40.0).abs() < 1e-9);
        assert!((found.level(3).unwrap() + 46.0206).abs() < 1e-3);
        assert_eq!(found.order(1), None);
        assert_eq!(found.order(40), None);
        // With no noise, distortion and noise is the distortion.
        assert!((thd_and_noise(&samples, rate, 1000.0) - found.thd()).abs() < 1e-12);
    }

    #[test]
    fn distortion_and_noise_together_are_both() {
        let rate = 96_000.0;
        let mut noise = crate::signal::Noise::new(5);
        // A tone of 1 on a mean, a third harmonic of 0.3 %, and noise of
        // 0.2 % root mean square.
        let samples: Vec<f64> = (0..96_000)
            .map(|n| {
                let turn = TAU * 1000.0 * f64::from(n) / rate;
                0.4 + turn.sin() + 0.003 * (3.0 * turn).sin() + 0.002 * noise.gaussian()
            })
            .collect();
        let made = (0.003f64.powi(2) / 2.0 + 0.002f64.powi(2)).sqrt() / (1.0 / 2f64.sqrt());
        let found = thd_and_noise(&samples, rate, 1000.0);
        // The noise is 96 000 samples of chance: its level is within 1 %.
        assert!((found / made - 1.0).abs() < 0.01, "{found} for {made}");
        // The harmonics alone are read through the noise.
        let harmonics = harmonics(&samples, rate, 1000.0, 5);
        assert!((harmonics.thd() / 0.003 - 1.0).abs() < 0.01);
        assert_eq!(thd_and_noise(&[], rate, 1000.0), 0.0);
        assert_eq!(thd_and_noise(&[0.0; 96], rate, 1000.0), 0.0);
        // Measured as a run is: over the whole cycles of its second half.
        let found = measure(&samples[..2000], rate, 1000.0, 5).unwrap();
        assert_eq!(found.samples, 960);
        assert_eq!(
            found.harmonics,
            super::harmonics(&samples[1040..2000], rate, 1000.0, 5)
        );
        assert_eq!(
            found.thd_and_noise,
            thd_and_noise(&samples[1040..2000], rate, 1000.0)
        );
        assert_eq!(measure(&samples[..150], rate, 1000.0, 5), None);
        assert_eq!(measure(&samples, rate, 0.0, 5), None);
    }

    #[test]
    fn what_two_tones_make_together_is_found_by_each_measure() {
        let rate = 96_000.0;
        // SMPTE's tones, 60 Hz and 7 kHz at four to one, with sidebands
        // of 60 and 120 Hz on the high tone.
        let tone = |frequency: f64, amplitude: f64, n: usize| {
            amplitude * (TAU * frequency * n as f64 / rate).cos()
        };
        let count = whole_cycles_of(rate, &[60.0, 7000.0], 20_000);
        // They repeat together every twentieth of a second.
        assert_eq!(count, 19_200);
        let samples: Vec<f64> = (0..count)
            .map(|n| {
                tone(60.0, 0.8, n)
                    + tone(7000.0, 0.2, n)
                    + tone(6940.0, 0.002, n)
                    + tone(7060.0, 0.002, n)
                    + tone(7120.0, 0.001, n)
                    // A harmonic of the low tone is not theirs together.
                    + tone(180.0, 0.01, n)
            })
            .collect();
        let found = two_tone(&samples, rate, 7000.0, 60.0, 3);
        assert!((found.low.0 - 0.8).abs() < 1e-12 && found.low.1 == 60.0);
        assert!((found.high.0 - 0.2).abs() < 1e-12 && found.high.1 == 7000.0);
        let made = (2.0 * 0.002f64.powi(2) + 0.001f64.powi(2)).sqrt() / 0.2;
        assert!((found.smpte() - made).abs() < 1e-12, "{}", found.smpte());
        // Up to the third order: each tone once or twice with the other.
        let at: Vec<f64> = found.products.iter().map(|p| p.frequency).collect();
        assert_eq!(at, [6880.0, 6940.0, 7060.0, 7120.0, 13_940.0, 14_060.0]);
        assert_eq!(found.products[1].order(), 2);
        assert_eq!(found.products[0].order(), 3);

        // CCIF's, 19 and 20 kHz alike, with a difference tone at 1 kHz
        // and third-order products at 18 and 21 kHz.
        let count = whole_cycles_of(rate, &[19_000.0, 20_000.0], 10_000);
        assert_eq!(count, 9984);
        let samples: Vec<f64> = (0..count)
            .map(|n| {
                tone(19_000.0, 0.5, n)
                    + tone(20_000.0, 0.5, n)
                    + tone(1000.0, 0.004, n)
                    + tone(18_000.0, 0.001, n)
                    + tone(21_000.0, 0.003, n)
            })
            .collect();
        let found = two_tone(&samples, rate, 19_000.0, 20_000.0, 3);
        assert!((found.difference() - 0.004).abs() < 1e-12);
        assert!((found.third() - 0.004).abs() < 1e-12);
        let all = (0.004f64.powi(2) + 0.001f64.powi(2) + 0.003f64.powi(2)).sqrt();
        assert!((found.total() - all / 0.5f64.hypot(0.5)).abs() < 1e-12);
        // Nothing made together reads as nothing.
        let clean: Vec<f64> = (0..count)
            .map(|n| tone(19_000.0, 0.5, n) + tone(20_000.0, 0.5, n))
            .collect();
        assert!(two_tone(&clean, rate, 19_000.0, 20_000.0, 5).total() < 1e-12);
        assert_eq!(whole_cycles_of(rate, &[], 100), 0);
        assert_eq!(two_tone(&[], rate, 1.0, 2.0, 3).total(), 0.0);
    }

    #[test]
    fn harmonics_stop_at_half_the_rate() {
        let samples = vec![0.0; 480];
        assert_eq!(
            harmonics(&samples, 48_000.0, 10_000.0, 9).harmonics.len(),
            1
        );
        assert_eq!(whole_cycles(48_000.0, 10.0, 480), 0);
        assert_eq!(harmonics(&samples, 48_000.0, 1000.0, 9).thd(), 0.0);
    }
}
