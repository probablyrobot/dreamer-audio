//! Audio analysis. One crate, used natively by the backend and as
//! WebAssembly by the analysis pane, so both compute the same numbers.
//!
//! It must keep building for `wasm32-unknown-unknown`: no threads, files or
//! clocks here.

pub mod fft;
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
    }
}
