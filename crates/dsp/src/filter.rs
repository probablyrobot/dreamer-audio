//! A signal through something whose impulse response is known: a
//! cabinet's, a room's.

use crate::fft::{Complex, fft, inverse};

/// A signal convolved with an impulse response: what comes out of
/// something that answers one sample of 1 with `response`. As long as
/// both together, less one; empty if either is.
pub fn convolved(signal: &[f64], response: &[f64]) -> Vec<f64> {
    if signal.is_empty() || response.is_empty() {
        return Vec::new();
    }
    let length = signal.len() + response.len() - 1;
    // Short ones as the sum is written: nothing is rounded on the way.
    if signal.len().min(response.len()) <= 32 {
        let mut out = vec![0.0; length];
        for (n, a) in signal.iter().enumerate() {
            for (m, b) in response.iter().enumerate() {
                out[n + m] += a * b;
            }
        }
        return out;
    }
    // Long ones as a product of their transforms.
    let size = length.next_power_of_two();
    let lifted = |samples: &[f64]| {
        let mut data = vec![Complex::new(0.0, 0.0); size];
        for (slot, sample) in data.iter_mut().zip(samples) {
            *slot = Complex::new(*sample, 0.0);
        }
        fft(&mut data);
        data
    };
    let mut product = lifted(signal);
    for (a, b) in product.iter_mut().zip(lifted(response)) {
        *a = a.times(b);
    }
    inverse(&mut product);
    product[..length].iter().map(|value| value.re).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal;

    #[test]
    fn one_sample_of_one_leaves_a_signal_as_it_is_and_a_later_one_delays_it() {
        let tone = signal::sine(1000.0, 0.5, 48_000.0, 4800);
        assert_eq!(convolved(&tone, &[1.0]), tone);
        // Long enough to go by way of the transforms.
        let mut late = vec![0.0; 100];
        late[40] = 0.5;
        let out = convolved(&tone, &late);
        assert_eq!(out.len(), tone.len() + 99);
        for (n, sample) in tone.iter().enumerate() {
            assert!((out[n + 40] - sample * 0.5).abs() < 1e-12, "{n}");
        }
        assert!(out[..40].iter().all(|sample| sample.abs() < 1e-12));
        assert!(convolved(&tone, &[]).is_empty());
        assert!(convolved(&[], &late).is_empty());
    }

    #[test]
    fn both_ways_of_working_it_out_agree_and_a_mean_of_two_dips_as_it_must() {
        // The mean of a sample and the one before passes a tone of
        // frequency f at cos(pi f / rate): 0.7071 at a quarter of the rate.
        let rate = 48_000.0;
        let tone = signal::sine(12_000.0, 1.0, rate, 4800);
        let out = convolved(&tone, &[0.5, 0.5]);
        // Its samples there never land on its peaks, so by its root mean
        // square over whole cycles: the amplitude over the root of two.
        let whole = &out[100..4700];
        let rms = (whole.iter().map(|s| s * s).sum::<f64>() / whole.len() as f64).sqrt();
        assert!(
            (rms - 0.5_f64.sqrt() / 2.0_f64.sqrt()).abs() < 1e-9,
            "{rms}"
        );
        // The same response padded so that the transforms are used.
        let mut padded = vec![0.0; 64];
        padded[..2].copy_from_slice(&[0.5, 0.5]);
        let long = convolved(&tone, &padded);
        for (a, b) in out.iter().zip(&long) {
            assert!((a - b).abs() < 1e-12);
        }
    }
}
