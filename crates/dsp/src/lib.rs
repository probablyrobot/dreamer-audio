//! Audio analysis. One crate, used natively by the backend and as
//! WebAssembly by the analysis pane, so both compute the same numbers.
//!
//! It must keep building for `wasm32-unknown-unknown`: no threads, files or
//! clocks here.

/// Root mean square of a block of samples. Zero for an empty block.
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / samples.len() as f64).sqrt() as f32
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
}
