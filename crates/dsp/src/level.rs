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
}
