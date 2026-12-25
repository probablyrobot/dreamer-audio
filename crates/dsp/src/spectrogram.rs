//! How a signal's spectrum changes over time.

use crate::fft::{Complex, Window, fft, power_of_two_within};

/// Spectra of one block after another.
#[derive(Debug, Clone, PartialEq)]
pub struct Spectrogram {
    /// The time of the middle of the first block, in seconds.
    pub start: f64,
    /// The time from one block's middle to the next.
    pub step: f64,
    /// The frequency from one bin to the next, in hertz.
    pub bin: f64,
    /// For each block, the amplitude (peak) of a tone at each bin from
    /// nothing to half the rate.
    pub columns: Vec<Vec<f64>>,
}

impl Spectrogram {
    pub fn time(&self, column: usize) -> f64 {
        self.start + self.step * column as f64
    }

    pub fn frequency(&self, bin: usize) -> f64 {
        self.bin * bin as f64
    }

    /// The column whose block is centred nearest a time.
    pub fn column_at(&self, time: f64) -> usize {
        (((time - self.start) / self.step).round().max(0.0) as usize)
            .min(self.columns.len().saturating_sub(1))
    }
}

/// The spectrogram of a signal: blocks of `size` samples (taken down to a
/// power of two), each `hop` samples after the one before. A signal
/// shorter than a block has no columns.
pub fn spectrogram(
    samples: &[f64],
    rate: f64,
    size: usize,
    hop: usize,
    window: Window,
) -> Spectrogram {
    let size = power_of_two_within(size).max(2);
    let hop = hop.max(1);
    let weights = window.values(size);
    let scale = 2.0 / (size as f64 * window.gain());
    let mut columns = Vec::new();
    let mut start = 0;
    while start + size <= samples.len() {
        let mut data: Vec<Complex> = samples[start..start + size]
            .iter()
            .zip(&weights)
            .map(|(sample, weight)| Complex::new(sample * weight, 0.0))
            .collect();
        fft(&mut data);
        columns.push(
            data[..=size / 2]
                .iter()
                .enumerate()
                .map(|(bin, value)| {
                    let once = bin == 0 || bin == size / 2;
                    value.size() * if once { scale / 2.0 } else { scale }
                })
                .collect(),
        );
        start += hop;
    }
    Spectrogram {
        start: size as f64 / 2.0 / rate,
        step: hop as f64 / rate,
        bin: rate / size as f64,
        columns,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::{Sweep, sine};

    fn loudest(column: &[f64]) -> usize {
        (0..column.len())
            .max_by(|a, b| column[*a].total_cmp(&column[*b]))
            .unwrap()
    }

    #[test]
    fn one_tone_then_another_shows_as_each_in_its_time() {
        let rate = 48_000.0;
        // Tones on bins of a 1024-sample block: 1500 Hz, then 6000 Hz.
        let mut samples = sine(1500.0, 0.5, rate, 24_000);
        samples.extend(sine(6000.0, 0.2, rate, 24_000));
        let found = spectrogram(&samples, rate, 1024, 256, Window::Hann);
        assert_eq!(found.columns.len(), (48_000 - 1024) / 256 + 1);
        assert_eq!(found.columns[0].len(), 513);
        assert!((found.bin - 46.875).abs() < 1e-12);
        assert!((found.time(0) - 512.0 / rate).abs() < 1e-12);
        assert!((found.step - 256.0 / rate).abs() < 1e-12);

        let early = &found.columns[found.column_at(0.25)];
        assert_eq!(found.frequency(loudest(early)), 1500.0);
        assert!((early[32] - 0.5).abs() < 1e-9);
        assert!(early[128] < 1e-9);
        let late = &found.columns[found.column_at(0.75)];
        assert_eq!(found.frequency(loudest(late)), 6000.0);
        assert!((late[128] - 0.2).abs() < 1e-9);
        assert!(late[32] < 1e-9);
        // The block across the change holds some of each.
        let across = &found.columns[found.column_at(0.5)];
        assert!(across[32] > 0.1 && across[128] > 0.04);
        assert_eq!(found.column_at(99.0), found.columns.len() - 1);
        assert_eq!(found.column_at(-1.0), 0);
    }

    #[test]
    fn a_sweep_climbs_as_it_was_made_to() {
        let rate = 48_000.0;
        let sweep = Sweep {
            start: 100.0,
            stop: 12_800.0,
            seconds: 2.0,
        };
        let samples = sweep.samples(rate, 0.0);
        let found = spectrogram(&samples, rate, 2048, 512, Window::Hann);
        for time in [0.4, 0.8, 1.2, 1.6] {
            let column = &found.columns[found.column_at(time)];
            let at = found.frequency(loudest(column));
            let made = sweep.frequency(found.time(found.column_at(time)));
            // Within the range it sweeps through in one block.
            assert!((at / made - 1.0).abs() < 0.08, "{time}: {at} for {made}");
        }
        assert!(
            spectrogram(&samples[..100], rate, 2048, 512, Window::Hann)
                .columns
                .is_empty()
        );
    }
}
