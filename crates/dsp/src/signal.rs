//! Signals of known content: what a circuit is driven with, and what the
//! tests of this crate measure.

use std::f64::consts::TAU;

/// A sine from nothing: `amplitude * sin(2π f t)`.
pub fn sine(frequency: f64, amplitude: f64, rate: f64, count: usize) -> Vec<f64> {
    (0..count)
        .map(|n| amplitude * (TAU * frequency * n as f64 / rate).sin())
        .collect()
}

/// A sine that rises through the frequencies from `start` to `stop` over
/// `seconds`, an equal time in each octave, at an amplitude of one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sweep {
    pub start: f64,
    pub stop: f64,
    pub seconds: f64,
}

impl Sweep {
    /// Its phase at a time, in radians.
    fn phase(&self, time: f64) -> f64 {
        let octaves = (self.stop / self.start).ln();
        TAU * self.start * self.seconds / octaves * ((time / self.seconds * octaves).exp() - 1.0)
    }

    /// The frequency it is at, at a time.
    pub fn frequency(&self, time: f64) -> f64 {
        self.start * (self.stop / self.start).powf(time / self.seconds)
    }

    /// When it is at a frequency.
    pub fn time_of(&self, frequency: f64) -> f64 {
        self.seconds * (frequency / self.start).ln() / (self.stop / self.start).ln()
    }

    /// Its samples. It comes in and goes out over `fade` seconds, so that
    /// it neither starts nor stops with a click.
    pub fn samples(&self, rate: f64, fade: f64) -> Vec<f64> {
        let count = (self.seconds * rate).round() as usize;
        (0..count)
            .map(|n| {
                let time = n as f64 / rate;
                let edge = time.min(self.seconds - time);
                let gain = if fade > 0.0 && edge < fade {
                    0.5 - 0.5 * (std::f64::consts::PI * edge / fade).cos()
                } else {
                    1.0
                };
                gain * self.phase(time).sin()
            })
            .collect()
    }
}

/// Noise that is the same every time: for tests, and for a noise floor to
/// measure against. Not for anything that must be unpredictable.
#[derive(Debug, Clone)]
pub struct Noise {
    state: u64,
}

impl Noise {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
        }
    }

    /// Evenly spread from -1 to 1.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> f64 {
        // xorshift64*.
        self.state ^= self.state >> 12;
        self.state ^= self.state << 25;
        self.state ^= self.state >> 27;
        let bits = self.state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
        bits as f64 / (1u64 << 52) as f64 - 1.0
    }

    /// Normally spread, with a mean of nothing and a root mean square of
    /// one.
    pub fn gaussian(&mut self) -> f64 {
        // Box and Muller's.
        let a = (self.next() + 1.0) / 2.0;
        let b = (self.next() + 1.0) / 2.0;
        (-2.0 * a.max(1e-300).ln()).sqrt() * (TAU * b).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sweep_spends_as_long_in_each_octave() {
        let sweep = Sweep {
            start: 20.0,
            stop: 20_480.0,
            seconds: 10.0,
        };
        // Ten octaves in ten seconds.
        for octave in 0..=10 {
            let time = f64::from(octave);
            let frequency = 20.0 * 2f64.powi(octave);
            assert!((sweep.frequency(time) / frequency - 1.0).abs() < 1e-12);
            assert!((sweep.time_of(frequency) - time).abs() < 1e-9);
        }
        // Its frequency is how fast its phase turns.
        let rate = 96_000.0;
        let time = 6.3;
        let turned = sweep.phase(time + 0.5 / rate) - sweep.phase(time - 0.5 / rate);
        assert!((turned * rate / TAU / sweep.frequency(time) - 1.0).abs() < 1e-6);
        let samples = sweep.samples(rate, 0.01);
        assert_eq!(samples.len(), 960_000);
        assert_eq!(samples[0], 0.0);
        assert!(samples[1].abs() < 1e-6 && samples[959_999].abs() < 1e-4);
        let loudest = samples.iter().fold(0f64, |most, s| most.max(s.abs()));
        assert!((loudest - 1.0).abs() < 1e-3);
    }

    #[test]
    fn the_noise_is_the_same_each_time_and_of_the_spread_it_says() {
        let mut one = Noise::new(3);
        let mut other = Noise::new(3);
        let even: Vec<f64> = (0..100_000).map(|_| one.next()).collect();
        assert!(even.iter().zip(0..).all(|(v, _)| *v == other.next()));
        assert!(even.iter().all(|v| (-1.0..1.0).contains(v)));
        let mean = even.iter().sum::<f64>() / 1e5;
        let square = even.iter().map(|v| v * v).sum::<f64>() / 1e5;
        // Evenly from -1 to 1: a mean of nothing, a mean square of a third.
        assert!(mean.abs() < 0.01 && (square - 1.0 / 3.0).abs() < 0.01);
        let normal: Vec<f64> = (0..100_000).map(|_| one.gaussian()).collect();
        let mean = normal.iter().sum::<f64>() / 1e5;
        let square = normal.iter().map(|v| v * v).sum::<f64>() / 1e5;
        assert!(mean.abs() < 0.01 && (square - 1.0).abs() < 0.02);
        // About 4.6 % of a normal spread is beyond two.
        let beyond = normal.iter().filter(|v| v.abs() > 2.0).count() as f64 / 1e5;
        assert!((beyond - 0.0455).abs() < 0.005, "{beyond}");
        assert!((sine(1000.0, 2.0, 48_000.0, 13)[12] - 2.0).abs() < 1e-12);
    }
}
