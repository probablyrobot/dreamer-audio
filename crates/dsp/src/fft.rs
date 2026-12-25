//! The Fourier transform, windows, and the spectrum of a signal.

use std::f64::consts::{PI, TAU};

/// A complex number.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const ZERO: Self = Self { re: 0.0, im: 0.0 };

    pub fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub fn size(self) -> f64 {
        self.re.hypot(self.im)
    }

    /// Its angle in radians, from -π to π.
    pub fn angle(self) -> f64 {
        self.im.atan2(self.re)
    }

    pub fn conjugate(self) -> Self {
        Self::new(self.re, -self.im)
    }

    pub fn plus(self, other: Self) -> Self {
        Self::new(self.re + other.re, self.im + other.im)
    }

    pub fn minus(self, other: Self) -> Self {
        Self::new(self.re - other.re, self.im - other.im)
    }

    pub fn times(self, other: Self) -> Self {
        Self::new(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }

    pub fn scaled(self, by: f64) -> Self {
        Self::new(self.re * by, self.im * by)
    }
}

/// The largest power of two that is not more than `length`; zero for zero.
pub fn power_of_two_within(length: usize) -> usize {
    if length == 0 {
        0
    } else {
        1 << (usize::BITS - 1 - length.leading_zeros())
    }
}

fn transform(data: &mut [Complex], inverse: bool) {
    let size = data.len();
    assert!(
        size.is_power_of_two(),
        "the transform is of a power of two of points, not {size}"
    );
    // Each point to where its index read backwards puts it.
    let mut reversed = 0;
    for index in 1..size {
        let mut bit = size >> 1;
        while reversed & bit != 0 {
            reversed ^= bit;
            bit >>= 1;
        }
        reversed |= bit;
        if index < reversed {
            data.swap(index, reversed);
        }
    }
    let sign = if inverse { 1.0 } else { -1.0 };
    let mut length = 2;
    while length <= size {
        // The turn of each step is worked out afresh, not multiplied up,
        // so the error does not grow along a long transform.
        let step = sign * TAU / length as f64;
        for start in (0..size).step_by(length) {
            for offset in 0..length / 2 {
                let angle = step * offset as f64;
                let turn = Complex::new(angle.cos(), angle.sin());
                let even = data[start + offset];
                let odd = data[start + offset + length / 2].times(turn);
                data[start + offset] = even.plus(odd);
                data[start + offset + length / 2] = even.minus(odd);
            }
        }
        length <<= 1;
    }
    if inverse {
        let scale = 1.0 / size as f64;
        for value in data {
            *value = value.scaled(scale);
        }
    }
}

/// The discrete Fourier transform, in place: `X[k] = Σ x[n] e^(-2πikn/N)`.
/// The number of points must be a power of two.
pub fn fft(data: &mut [Complex]) {
    transform(data, false);
}

/// The transform back, in place, with the 1/N.
pub fn inverse(data: &mut [Complex]) {
    transform(data, true);
}

/// What a block of samples is multiplied by before its transform, so that
/// a tone between two bins does not spill over all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// None. Right only for a block that holds whole cycles of everything
    /// in it.
    Rectangular,
    /// The usual choice: little spill, a main lobe four bins wide.
    Hann,
    Hamming,
    /// Four terms, 92 dB down: for seeing small things beside large ones.
    BlackmanHarris,
    /// Reads the amplitude of a tone between bins to within 0.01 dB, and
    /// tells two close tones apart worst.
    FlatTop,
}

impl Window {
    /// Its cosine terms: `w[n] = Σ (-1)^k a[k] cos(2πkn/N)`.
    fn terms(self) -> &'static [f64] {
        match self {
            Self::Rectangular => &[1.0],
            Self::Hann => &[0.5, 0.5],
            Self::Hamming => &[0.54, 0.46],
            Self::BlackmanHarris => &[0.358_75, 0.488_29, 0.141_28, 0.011_68],
            Self::FlatTop => &[
                0.215_578_95,
                0.416_631_58,
                0.277_263_158,
                0.083_578_947,
                0.006_947_368,
            ],
        }
    }

    /// Its values for a block of `size` samples. It is the periodic form:
    /// the next block's first value would be this one's first.
    pub fn values(self, size: usize) -> Vec<f64> {
        let terms = self.terms();
        (0..size)
            .map(|n| {
                let turn = TAU * n as f64 / size as f64;
                terms
                    .iter()
                    .enumerate()
                    .map(|(k, a)| {
                        let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                        sign * a * (turn * k as f64).cos()
                    })
                    .sum()
            })
            .collect()
    }

    /// The mean of its values: what it makes of a tone's amplitude.
    pub fn gain(self) -> f64 {
        self.terms()[0]
    }

    /// How many bins of noise each bin takes in: the width of a filter
    /// with a flat top that would let the same noise through.
    pub fn noise_bandwidth(self) -> f64 {
        let terms = self.terms();
        let squares = terms[0] * terms[0] + terms[1..].iter().map(|a| a * a / 2.0).sum::<f64>();
        squares / (terms[0] * terms[0])
    }
}

/// What a signal holds at each frequency from nothing to half the rate.
#[derive(Debug, Clone, PartialEq)]
pub struct Spectrum {
    /// The frequency between one bin and the next, in hertz. Bin `k` is at
    /// `k * bin`.
    pub bin: f64,
    pub window: Window,
    /// The amplitude (peak) a tone at each bin has, with the window's
    /// gain taken out. The first is the mean.
    pub amplitudes: Vec<f64>,
    /// The phase of each as a cosine, in radians. Empty for an average,
    /// which has none.
    pub phases: Vec<f64>,
}

impl Spectrum {
    pub fn frequency(&self, bin: usize) -> f64 {
        self.bin * bin as f64
    }

    /// The bin nearest a frequency.
    pub fn bin_of(&self, frequency: f64) -> usize {
        ((frequency / self.bin).round().max(0.0) as usize).min(self.amplitudes.len() - 1)
    }

    /// The largest bin that is not the mean, and where: between bins, a
    /// parabola through it and its neighbours (in decibels) says where the
    /// tone is. A tone that leaves its neighbours empty is on its bin.
    pub fn peak(&self) -> Option<(f64, f64)> {
        let at = (1..self.amplitudes.len())
            .max_by(|a, b| self.amplitudes[*a].total_cmp(&self.amplitudes[*b]))?;
        let level = |bin: usize| self.amplitudes[bin].max(1e-300).ln();
        let beside = |bin: usize| self.amplitudes[bin] > self.amplitudes[at] * 1e-6;
        if at + 1 >= self.amplitudes.len() || at < 2 || !beside(at - 1) || !beside(at + 1) {
            return Some((self.frequency(at), self.amplitudes[at]));
        }
        let (before, here, after) = (level(at - 1), level(at), level(at + 1));
        let bend = before - 2.0 * here + after;
        let offset = if bend == 0.0 {
            0.0
        } else {
            (0.5 * (before - after) / bend).clamp(-0.5, 0.5)
        };
        Some((self.bin * (at as f64 + offset), self.amplitudes[at]))
    }

    /// The root mean square of everything from `low` to `high` hertz, as
    /// the bins have it: right for noise and for tones alike, since the
    /// window's widening of each is taken out. The mean is left out; a
    /// window spreads it over the first few bins, so start above them
    /// when the signal has one.
    pub fn rms_between(&self, low: f64, high: f64) -> f64 {
        let width = self.window.noise_bandwidth();
        let sum: f64 = self
            .amplitudes
            .iter()
            .enumerate()
            .filter(|(bin, _)| {
                let frequency = self.frequency(*bin);
                *bin > 0 && frequency >= low && frequency <= high
            })
            .map(|(_, amplitude)| amplitude * amplitude / 2.0)
            .sum();
        (sum / width).sqrt()
    }

    /// Noise in a band of one hertz at each bin, as a root mean square:
    /// volts in a root hertz for a signal in volts.
    pub fn density(&self) -> Vec<f64> {
        let width = self.window.noise_bandwidth() * self.bin;
        self.amplitudes
            .iter()
            .map(|amplitude| amplitude / (2.0 * width).sqrt())
            .collect()
    }
}

fn block(samples: &[f64], window: &[f64]) -> Vec<Complex> {
    let mut data: Vec<Complex> = samples
        .iter()
        .zip(window)
        .map(|(sample, weight)| Complex::new(sample * weight, 0.0))
        .collect();
    fft(&mut data);
    data.truncate(samples.len() / 2 + 1);
    data
}

/// The spectrum of the last power-of-two samples of a signal.
pub fn spectrum(samples: &[f64], rate: f64, window: Window) -> Spectrum {
    let size = power_of_two_within(samples.len());
    if size < 2 {
        return Spectrum {
            bin: rate,
            window,
            amplitudes: vec![samples.last().copied().unwrap_or(0.0)],
            phases: vec![0.0],
        };
    }
    let bins = block(&samples[samples.len() - size..], &window.values(size));
    let scale = 2.0 / (size as f64 * window.gain());
    Spectrum {
        bin: rate / size as f64,
        window,
        amplitudes: bins
            .iter()
            .enumerate()
            .map(|(bin, value)| {
                // The mean and the bin at half the rate have no twin.
                let once = bin == 0 || bin == size / 2;
                value.size() * if once { scale / 2.0 } else { scale }
            })
            .collect(),
        phases: bins.iter().map(|value| value.angle()).collect(),
    }
}

/// The spectrum of a signal as the average over blocks of `size` samples,
/// each half over the one before: what a noisy signal holds, steadied.
/// The powers are averaged, so noise comes to its true level. `size` is
/// taken down to a power of two, and to the signal's length.
pub fn averaged(samples: &[f64], rate: f64, size: usize, window: Window) -> Spectrum {
    let size = power_of_two_within(size.min(samples.len()));
    if size < 2 {
        return spectrum(samples, rate, window);
    }
    let weights = window.values(size);
    let scale = 2.0 / (size as f64 * window.gain());
    let mut powers = vec![0.0; size / 2 + 1];
    let mut blocks = 0;
    let mut start = 0;
    while start + size <= samples.len() {
        for (power, value) in powers
            .iter_mut()
            .zip(block(&samples[start..start + size], &weights))
        {
            *power += value.re * value.re + value.im * value.im;
        }
        blocks += 1;
        start += size / 2;
    }
    Spectrum {
        bin: rate / size as f64,
        window,
        amplitudes: powers
            .iter()
            .enumerate()
            .map(|(bin, power)| {
                let once = bin == 0 || bin == size / 2;
                (power / f64::from(blocks)).sqrt() * if once { scale / 2.0 } else { scale }
            })
            .collect(),
        phases: Vec::new(),
    }
}

/// A phase brought to within half a turn of nothing.
pub fn wrapped(phase: f64) -> f64 {
    let turned = (phase + PI).rem_euclid(TAU) - PI;
    if turned == -PI { PI } else { turned }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal;

    const WINDOWS: [Window; 5] = [
        Window::Rectangular,
        Window::Hann,
        Window::Hamming,
        Window::BlackmanHarris,
        Window::FlatTop,
    ];

    #[test]
    fn the_transform_is_the_sum_it_stands_for_and_comes_back() {
        let mut noise = signal::Noise::new(7);
        let points: Vec<Complex> = (0..64)
            .map(|_| Complex::new(noise.next(), noise.next()))
            .collect();
        let mut fast = points.clone();
        fft(&mut fast);
        for (k, found) in fast.iter().enumerate() {
            let mut sum = Complex::ZERO;
            for (n, point) in points.iter().enumerate() {
                let angle = -TAU * (k * n) as f64 / 64.0;
                sum = sum.plus(point.times(Complex::new(angle.cos(), angle.sin())));
            }
            assert!(
                found.minus(sum).size() < 1e-12,
                "{k}: {found:?} for {sum:?}"
            );
        }
        inverse(&mut fast);
        for (back, point) in fast.iter().zip(&points) {
            assert!(back.minus(*point).size() < 1e-14);
        }
        assert_eq!(power_of_two_within(1000), 512);
        assert_eq!(power_of_two_within(1024), 1024);
        assert_eq!(power_of_two_within(0), 0);
    }

    #[test]
    fn a_tone_on_a_bin_reads_its_amplitude_and_phase_through_every_window() {
        let rate = 48_000.0;
        let size = 4096;
        // Bin 100, on a mean of a quarter.
        let frequency = 100.0 * rate / size as f64;
        let samples: Vec<f64> = (0..size)
            .map(|n| 0.25 + 0.8 * (TAU * frequency * n as f64 / rate + 0.6).cos())
            .collect();
        for window in WINDOWS {
            let found = spectrum(&samples, rate, window);
            assert_eq!(found.amplitudes.len(), size / 2 + 1);
            assert!((found.bin - rate / size as f64).abs() < 1e-12);
            assert!(
                (found.amplitudes[100] - 0.8).abs() < 1e-9,
                "{window:?}: {}",
                found.amplitudes[100]
            );
            assert!((found.phases[100] - 0.6).abs() < 1e-9, "{window:?}");
            assert!((found.amplitudes[0] - 0.25).abs() < 1e-9, "{window:?}");
            assert_eq!(found.bin_of(frequency), 100);
            let (at, amplitude) = found.peak().unwrap();
            assert!((at - frequency).abs() < 1e-6 && (amplitude - 0.8).abs() < 1e-9);
            // Far from the tone there is nothing.
            assert!(found.amplitudes[1000] < 1e-9, "{window:?}");
            // And the bins together hold the tone's root mean square,
            // from above where the window spreads the mean.
            let rms = found.rms_between(100.0, rate / 2.0);
            assert!((rms - 0.8 / 2f64.sqrt()).abs() < 1e-9, "{window:?}: {rms}");
        }
    }

    #[test]
    fn a_tone_between_bins_is_still_found() {
        let rate = 48_000.0;
        let size = 4096;
        let frequency = 100.37 * rate / size as f64;
        let samples: Vec<f64> = signal::sine(frequency, 0.8, rate, size);
        // The flat top reads its amplitude; the others say where it is.
        let flat = spectrum(&samples, rate, Window::FlatTop);
        let (_, amplitude) = flat.peak().unwrap();
        assert!(
            (20.0 * (amplitude / 0.8).log10()).abs() < 0.01,
            "{amplitude}"
        );
        let hann = spectrum(&samples, rate, Window::Hann);
        let (at, amplitude) = hann.peak().unwrap();
        assert!((at / frequency - 1.0).abs() < 2e-4, "{at} for {frequency}");
        // Between bins a Hann window loses up to 1.42 dB.
        let lost = 20.0 * (amplitude / 0.8).log10();
        assert!((-1.42..0.0).contains(&lost), "{lost}");
        // With no window the tone spills everywhere; with one it does not.
        let none = spectrum(&samples, rate, Window::Rectangular);
        assert!(none.amplitudes[1000] > 1e-4);
        assert!(hann.amplitudes[1000] < 1e-7);
        let harris = spectrum(&samples, rate, Window::BlackmanHarris);
        assert!(harris.amplitudes[120] < 0.8 * 10f64.powf(-92.0 / 20.0));
    }

    #[test]
    fn averaged_noise_comes_to_its_level_and_its_density() {
        let rate = 48_000.0;
        let mut noise = signal::Noise::new(11);
        // White noise of a known root mean square, under a small tone.
        let sigma = 0.1;
        let tone = 0.02;
        let samples: Vec<f64> = (0..1 << 17)
            .map(|n| sigma * noise.gaussian() + tone * (TAU * 3000.0 * f64::from(n) / rate).sin())
            .collect();
        for window in [Window::Hann, Window::BlackmanHarris] {
            let found = averaged(&samples, rate, 4096, window);
            assert!(found.phases.is_empty());
            // All of it together: the noise and the tone.
            let all = found.rms_between(0.0, rate / 2.0);
            let made = (sigma * sigma + tone * tone / 2.0).sqrt();
            assert!(
                (all / made - 1.0).abs() < 0.02,
                "{window:?}: {all} for {made}"
            );
            // White noise is spread evenly: σ over the root of half the rate.
            let density = found.density();
            let mean = density[200..1800].iter().sum::<f64>() / 1600.0;
            let flat = sigma / (rate / 2.0).sqrt();
            // The mean of amplitudes of noise is under its root mean
            // square by √(π/4); with 63 blocks averaged, by about 0.4 %.
            assert!(
                (mean / flat - 1.0).abs() < 0.03,
                "{window:?}: {mean} for {flat}"
            );
            // The tone stands 10 dB and more over the noise beside it, and
            // reads a little high for the noise in its own bin.
            let bin = found.bin_of(3000.0);
            assert!((found.amplitudes[bin] / tone - 1.0).abs() < 0.1);
            assert!(found.amplitudes[bin] > 3.0 * found.amplitudes[bin + 20]);
        }
        // Too short for an average is one block.
        let short = averaged(&samples[..100], rate, 4096, Window::Hann);
        assert_eq!(short.amplitudes.len(), 33);
    }

    #[test]
    fn windows_have_the_gains_and_widths_the_books_give() {
        for (window, gain, width) in [
            (Window::Rectangular, 1.0, 1.0),
            (Window::Hann, 0.5, 1.5),
            (Window::Hamming, 0.54, 1.3628),
            (Window::BlackmanHarris, 0.358_75, 2.0044),
            (Window::FlatTop, 0.215_578_95, 3.7702),
        ] {
            let values = window.values(1024);
            let mean = values.iter().sum::<f64>() / 1024.0;
            let squares = values.iter().map(|v| v * v).sum::<f64>() / 1024.0;
            assert!((mean - gain).abs() < 1e-12, "{window:?}");
            assert!((window.gain() - gain).abs() < 1e-12);
            assert!((squares / (mean * mean) - width).abs() < 1e-3, "{window:?}");
            assert!(
                (window.noise_bandwidth() - width).abs() < 1e-3,
                "{window:?}"
            );
        }
        assert!((wrapped(3.5 * PI) + 0.5 * PI).abs() < 1e-12);
        assert_eq!(wrapped(PI), PI);
    }
}
