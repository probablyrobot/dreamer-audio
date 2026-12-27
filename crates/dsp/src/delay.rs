//! How long a sound takes to come back: a probe that is sent out, and
//! where in what was heard it is found.
//!
//! The probe is a short sweep, so that it is like nothing but itself a
//! moment later or earlier: what was heard is held against it at every
//! delay, and the delay at which the two agree most is the answer.
//! How well they agree there says whether anything came back at all.

use std::f64::consts::PI;

/// How long the probe is, in seconds.
pub const PROBE: f64 = 0.05;
/// Where the probe's sweep starts and ends, in hertz.
pub const SWEPT: [f64; 2] = [500.0, 6000.0];
/// How far the delay at which what was heard agrees most with the
/// probe must stand above the others, as a multiple of their root mean
/// square, to be taken as the probe come back. Noise alone gives about
/// 4.5 over a second of delays, and a steady tone 1.4; under this
/// nothing is said to have been found.
pub const CLEAR: f64 = 8.0;
/// How well what was heard at that delay must agree with the probe,
/// from 0 to 1, besides: half of what is there must be the probe's. A
/// burst of something else stands out among the delays too, and agrees
/// little; so does a probe that came back fainter than the hum it came
/// back in, which is then not taken either.
pub const AGREES: f64 = 0.5;

/// The probe at so many samples a second: a sine swept evenly from the
/// one frequency to the other under a Hann window, its largest sample
/// one.
pub fn probe(rate: f64) -> Vec<f64> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let length = ((PROBE * rate).round() as usize).max(8);
    #[allow(clippy::cast_precision_loss)]
    let lasts = length as f64 / rate;
    let rises = (SWEPT[1] - SWEPT[0]) / lasts;
    #[allow(clippy::cast_precision_loss)]
    (0..length)
        .map(|n| {
            let time = n as f64 / rate;
            let window = 0.5 - 0.5 * (2.0 * PI * n as f64 / (length - 1) as f64).cos();
            window * (2.0 * PI * (SWEPT[0] * time + 0.5 * rises * time * time)).sin()
        })
        .collect()
}

/// Where the probe was found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Delay {
    /// How many samples after it was sent.
    pub samples: usize,
    /// How well what was heard there agrees with what was sent: 1 for
    /// the same shape, whatever its size and its sign, 0 for nothing
    /// alike. A faint echo under a hum is found, and agrees little.
    pub strength: f64,
    /// How far that delay stands above all the delays there are, as a
    /// multiple of their root mean square.
    pub stands: f64,
}

impl Delay {
    /// Whether it is the probe come back, and not what was there anyway.
    pub fn clear(&self) -> bool {
        self.stands >= CLEAR && self.strength >= AGREES
    }
}

/// Where in `heard` what was `sent` lies: `heard` starts at the sample
/// the first of `sent` went out. Nothing if what was heard is shorter
/// than what was sent, or either is silence.
pub fn found(sent: &[f64], heard: &[f64]) -> Option<Delay> {
    if sent.is_empty() || heard.len() < sent.len() {
        return None;
    }
    let of_sent: f64 = sent.iter().map(|sample| sample * sample).sum();
    let mut most = (0.0_f64, 0_usize);
    let mut squares = 0.0;
    let lags = heard.len() - sent.len() + 1;
    for lag in 0..lags {
        let alike: f64 = sent
            .iter()
            .zip(&heard[lag..])
            .map(|(sent, heard)| sent * heard)
            .sum();
        squares += alike * alike;
        if alike.abs() > most.0 {
            most = (alike.abs(), lag);
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let usual = (squares / lags as f64).sqrt();
    let of_heard: f64 = heard[most.1..most.1 + sent.len()]
        .iter()
        .map(|sample| sample * sample)
        .sum();
    let both = (of_sent * of_heard).sqrt();
    if both <= 0.0 || !both.is_finite() {
        return None;
    }
    Some(Delay {
        samples: most.1,
        strength: (most.0 / both).min(1.0),
        stands: most.0 / usual,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal;

    const RATE: f64 = 48_000.0;

    /// What a sound input hears: hum, hiss, and the probe if it comes.
    fn heard(delay: Option<usize>, size: f64) -> Vec<f64> {
        let mut hiss = signal::Noise::new(3);
        let mut heard: Vec<f64> = (0..24_000)
            .map(|n| {
                #[allow(clippy::cast_precision_loss)]
                let hum = 0.05 * (2.0 * PI * 220.0 * f64::from(n) / RATE).sin();
                0.01 * hiss.gaussian() + hum
            })
            .collect();
        if let Some(delay) = delay {
            for (n, sample) in probe(RATE).iter().enumerate() {
                heard[delay + n] += size * sample;
            }
        }
        heard
    }

    #[test]
    fn the_probe_is_a_short_sweep_of_full_size() {
        let probe = probe(RATE);
        assert_eq!(probe.len(), 2400);
        let peak = probe.iter().fold(0.0_f64, |peak, s| peak.max(s.abs()));
        assert!(peak > 0.99 && peak <= 1.0, "{peak}");
        assert!(probe[0].abs() < 1e-12 && probe[2399].abs() < 1e-9);
        // It is like itself only where it is: moved by a millisecond it
        // agrees with itself by less than a fifth.
        let mut moved = vec![0.0; 48];
        moved.extend(&probe);
        let alike: f64 = probe.iter().zip(&moved).map(|(a, b)| a * b).sum();
        let whole: f64 = probe.iter().map(|a| a * a).sum();
        assert!((alike / whole).abs() < 0.2, "{}", alike / whole);
    }

    #[test]
    fn a_probe_that_came_back_is_found_to_the_sample() {
        for delay in [0, 1, 613, 4801, 21_600] {
            for size in [0.3, -0.3, 0.1] {
                let found = found(&probe(RATE), &heard(Some(delay), size)).unwrap();
                assert_eq!(found.samples, delay, "{size}");
                assert!(found.clear(), "{delay} {size}: {}", found.stands);
                assert!(found.stands > 25.0, "{delay} {size}: {}", found.stands);
            }
        }
        // By itself it is itself.
        let alone = found(&probe(RATE), &probe(RATE)).unwrap();
        assert_eq!(alone.samples, 0);
        assert!((alone.strength - 1.0).abs() < 1e-12);
    }

    #[test]
    fn what_did_not_come_back_is_not_found() {
        // Hum and hiss alone: something is most alike, and not much.
        let none = found(&probe(RATE), &heard(None, 0.0)).unwrap();
        assert!(!none.clear(), "{}", none.stands);
        assert!(none.stands < 6.0 && none.strength < 0.3, "{none:?}");
        // Nor in a steady tone as loud as can be, within the sweep.
        let tone = signal::sine(1000.0, 1.0, RATE, 24_000);
        let none = found(&probe(RATE), &tone).unwrap();
        assert!(none.stands < 2.0, "{none:?}");
        // A burst of a tone, as loud as can be, stands out among the
        // delays and is nothing like the probe.
        let mut burst = heard(None, 0.0);
        for (n, sample) in signal::sine(440.0, 1.0, RATE, 9600).iter().enumerate() {
            burst[7000 + n] += sample;
        }
        let none = found(&probe(RATE), &burst).unwrap();
        assert!(!none.clear() && none.strength < 0.3, "{none:?}");
        // The probe fainter than the hum it came back in is where it
        // is, and is not taken: too little of what is there is it.
        let faint = found(&probe(RATE), &heard(Some(613), 0.02)).unwrap();
        assert_eq!(faint.samples, 613);
        assert!(faint.stands > CLEAR && !faint.clear(), "{faint:?}");
        // Silence, and too little of anything.
        assert_eq!(found(&probe(RATE), &vec![0.0; 24_000]), None);
        assert_eq!(found(&probe(RATE), &[0.5; 100]), None);
        assert_eq!(found(&[], &[0.5; 100]), None);
    }
}
