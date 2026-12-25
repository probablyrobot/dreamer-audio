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

/// How many samples at the end of a block span the most whole cycles of
/// `frequency` that fit in `longest` samples. Zero if not one fits.
pub fn whole_cycles(rate: f64, frequency: f64, longest: usize) -> usize {
    let cycle = rate / frequency;
    let cycles = (longest as f64 / cycle).floor();
    (cycles * cycle).round() as usize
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
}

/// The fundamental and up to `orders - 1` harmonics of it in samples that
/// span a whole number of its cycles (see [`whole_cycles`]).
pub fn harmonics(samples: &[f64], rate: f64, frequency: f64, orders: usize) -> Harmonics {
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
