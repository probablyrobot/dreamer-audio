//! Audio analysis. One crate, used natively by the backend and as
//! WebAssembly by the analysis pane, so both compute the same numbers.
//!
//! It must keep building for `wasm32-unknown-unknown`: no threads, files or
//! clocks here.

pub mod delay;
pub mod fft;
pub mod filter;
pub mod generator;
pub mod level;
pub mod resample;
pub mod response;
pub mod signal;
pub mod spectrogram;
pub mod tone;
pub mod wav;

/// Root mean square of a block of samples. Zero for an empty block.
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

/// A ratio of amplitudes in decibels.
pub fn decibels(ratio: f64) -> f64 {
    20.0 * ratio.abs().log10()
}

/// A root-mean-square voltage in dBV: decibels above one volt.
pub fn dbv(rms: f64) -> f64 {
    decibels(rms)
}

/// A root-mean-square voltage in dBu: decibels above 0.7746 V, the voltage
/// that gives a milliwatt to 600 Ω.
pub fn dbu(rms: f64) -> f64 {
    decibels(rms / 0.6f64.sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rms_of_nothing_is_zero() {
        assert_eq!(rms(&[]), 0.0);
    }

    #[test]
    fn rms_of_a_square_wave_is_its_amplitude() {
        let block = [0.5, -0.5, 0.5, -0.5];
        assert!((rms(&block) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn ten_times_is_twenty_decibels() {
        assert!((decibels(10.0) - 20.0).abs() < 1e-12);
        assert!((decibels(-0.5) + 6.0206).abs() < 1e-4);
        // A volt is 0 dBV and +2.22 dBu; 0.7746 V is 0 dBu; line level,
        // +4 dBu, is 1.228 V.
        assert_eq!(dbv(1.0), 0.0);
        assert!((dbu(1.0) - 2.218).abs() < 1e-3);
        assert!(dbu(0.774_596_669_241_483_4).abs() < 1e-12);
        assert!((dbu(1.228) - 4.0).abs() < 5e-3);
        assert!((dbv(0.316) + 10.0).abs() < 0.01);
    }
}
