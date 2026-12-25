//! How large a signal is.

/// The largest and the smallest value, the mean, and the root mean square
/// about nothing and about the mean.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub highest: f64,
    pub lowest: f64,
    pub mean: f64,
    /// Root mean square of the signal as it is.
    pub rms: f64,
    /// Root mean square of what is left without the mean: the alternating
    /// part.
    pub ac_rms: f64,
}

impl Level {
    /// The largest excursion from the mean, either way.
    pub fn peak(&self) -> f64 {
        (self.highest - self.mean).max(self.mean - self.lowest)
    }

    /// Peak over root mean square, of the alternating part: 1.414 for a
    /// sine, 1 for a square wave, more for anything spiky. Zero for
    /// silence.
    pub fn crest(&self) -> f64 {
        if self.ac_rms == 0.0 {
            0.0
        } else {
            self.peak() / self.ac_rms
        }
    }

    /// How far under clipping the signal is, in decibels, when the most
    /// it can swing from its mean either way is `limit`. Negative for a
    /// signal that is over; none for silence, which is infinitely under.
    pub fn headroom(&self, limit: f64) -> Option<f64> {
        let peak = self.peak();
        (peak > 0.0 && limit > 0.0).then(|| crate::decibels(limit / peak))
    }

    /// The power its alternating part gives a resistance, in watts for
    /// volts and ohms.
    pub fn power(&self, load: f64) -> f64 {
        power(self.ac_rms, load)
    }
}

/// The power a root-mean-square voltage gives a resistance.
pub fn power(rms: f64, load: f64) -> f64 {
    if load > 0.0 { rms * rms / load } else { 0.0 }
}

/// How much of a signal sits at its limits: the share of its samples in
/// runs of three or more within a thousandth of its swing of its highest
/// or lowest value. Next to nothing for a signal that is not clipped; a
/// sine clipped at half its amplitude spends two thirds of its time
/// there.
pub fn flat_tops(samples: &[f64]) -> f64 {
    if samples.len() < 3 {
        return 0.0;
    }
    let highest = samples.iter().copied().fold(f64::MIN, f64::max);
    let lowest = samples.iter().copied().fold(f64::MAX, f64::min);
    let near = (highest - lowest) * 1e-3;
    if near == 0.0 {
        return 0.0;
    }
    let mut held = 0;
    for limit in [highest, lowest] {
        let mut run = 0;
        for sample in samples.iter().chain(std::iter::once(&f64::NAN)) {
            if (sample - limit).abs() <= near {
                run += 1;
            } else {
                if run >= 3 {
                    held += run;
                }
                run = 0;
            }
        }
    }
    held as f64 / samples.len() as f64
}

/// The level of a block of samples. All zero for an empty block.
pub fn level(samples: &[f64]) -> Level {
    if samples.is_empty() {
        return Level {
            highest: 0.0,
            lowest: 0.0,
            mean: 0.0,
            rms: 0.0,
            ac_rms: 0.0,
        };
    }
    let count = samples.len() as f64;
    let mean = samples.iter().sum::<f64>() / count;
    let square = samples.iter().map(|s| s * s).sum::<f64>() / count;
    Level {
        highest: samples.iter().copied().fold(f64::MIN, f64::max),
        lowest: samples.iter().copied().fold(f64::MAX, f64::min),
        mean,
        rms: square.sqrt(),
        ac_rms: (square - mean * mean).max(0.0).sqrt(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_on_an_offset() {
        let samples: Vec<f64> = (0..1000)
            .map(|n| 2.0 + 0.5 * (std::f64::consts::TAU * f64::from(n) / 100.0).sin())
            .collect();
        let found = level(&samples);
        assert!((found.mean - 2.0).abs() < 1e-12);
        assert!((found.highest - 2.5).abs() < 1e-12);
        assert!((found.lowest - 1.5).abs() < 1e-12);
        assert!((found.ac_rms - 0.5 / 2f64.sqrt()).abs() < 1e-12);
        assert!((found.peak() - 0.5).abs() < 1e-12);
        assert!((found.rms - (4.0 + 0.125f64).sqrt()).abs() < 1e-12);
        assert_eq!(level(&[]).rms, 0.0);
    }

    #[test]
    fn crest_headroom_and_power_of_known_shapes() {
        let turn = |n: u32| std::f64::consts::TAU * f64::from(n) / 1000.0;
        // A sine of 10 V peak on 3 V.
        let sine: Vec<f64> = (0..10_000).map(|n| 3.0 + 10.0 * turn(n).sin()).collect();
        let found = level(&sine);
        assert!((found.crest() - 2f64.sqrt()).abs() < 1e-9);
        // 10 V of a possible 20: 6.02 dB to go.
        assert!((found.headroom(20.0).unwrap() - 6.0206).abs() < 1e-4);
        assert!((found.headroom(5.0).unwrap() + 6.0206).abs() < 1e-4);
        // 7.07 V into 8 Ω is 6.25 W.
        assert!((found.power(8.0) - 6.25).abs() < 1e-9);
        assert!((power(2.83, 8.0) - 1.0).abs() < 2e-3);
        assert_eq!(power(1.0, 0.0), 0.0);

        let square: Vec<f64> = (0..10_000)
            .map(|n| if n % 100 < 50 { 1.0 } else { -1.0 })
            .collect();
        assert!((level(&square).crest() - 1.0).abs() < 1e-12);
        // A pulse a hundredth of the time: its crest is the root of 99.
        let pulse: Vec<f64> = (0..10_000)
            .map(|n| if n % 100 == 0 { 1.0 } else { 0.0 })
            .collect();
        assert!((level(&pulse).crest() - 99f64.sqrt()).abs() < 1e-9);
        let silence = level(&[0.0; 10]);
        assert_eq!((silence.crest(), silence.headroom(1.0)), (0.0, None));
    }

    #[test]
    fn a_clipped_signal_is_told_from_one_that_is_not() {
        let turn = |n: u32| std::f64::consts::TAU * f64::from(n) / 1000.0;
        let sine: Vec<f64> = (0..10_000).map(|n| turn(n).sin()).collect();
        // A sine turns over at its top: a few samples near it, no more.
        assert!(flat_tops(&sine) < 0.05, "{}", flat_tops(&sine));
        // Clipped at half its amplitude it is at a limit for two thirds
        // of the time: beyond 30° until 150°, both ways.
        let clipped: Vec<f64> = sine.iter().map(|s| s.clamp(-0.5, 0.5)).collect();
        assert!((flat_tops(&clipped) - 2.0 / 3.0).abs() < 0.01);
        // Clipped one way only, a third.
        let one_way: Vec<f64> = sine.iter().map(|s| s.min(0.5)).collect();
        assert!((flat_tops(&one_way) - 1.0 / 3.0).abs() < 0.03);
        assert_eq!(flat_tops(&[0.3; 100]), 0.0);
        assert_eq!(flat_tops(&[]), 0.0);
    }
}
