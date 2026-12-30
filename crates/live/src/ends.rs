//! The two ends of what is played live: what comes in from a sound
//! input made volts and metered, and what goes out to a sound output
//! held under full scale by a limiter that nothing turns off.
//!
//! The limiter is there for whoever listens: a circuit with gain, a
//! knob turned up, a microphone that hears the loudspeaker. It has no
//! setting and no way round it: every sample that goes to a sound
//! output goes through [`Ends::give`]. Its figures are ours.
//!
//! As the rest of the crate, nothing here allocates or waits.

/// The most a sample that goes out is, of full scale: 1 dB under it.
pub const CEILING: f64 = 0.891_250_938_133_745_6;
/// How long the limiter takes to let go by a factor of e, in seconds.
pub const RELEASE: f64 = 0.1;
/// The loudest the limiter takes a sample to be, of full scale: what is
/// louder is this loud to it, so that one absurd sample does not keep
/// the sound down for longer than a third of a second.
pub const LOUDEST: f64 = 16.0;
/// A sample that came in at this much of full scale or more is counted
/// as one the input clipped.
pub const CLIPPED: f64 = 0.999;

/// What the ends saw since they were last read.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Seen {
    /// The largest sample that came in, of full scale.
    pub in_peak: f64,
    /// The largest that went out, of full scale, after the limiter.
    pub out_peak: f64,
    /// Samples that came in at full scale: the input clipped.
    pub in_clipped: u64,
    /// Samples the limiter made smaller.
    pub limited: u64,
}

/// The ends of one stream.
#[derive(Debug, Clone)]
pub struct Ends {
    /// The envelope the limiter follows, of full scale.
    envelope: f64,
    /// What the envelope is multiplied by each sample as it lets go.
    falls: f64,
    seen: Seen,
}

impl Ends {
    /// For a stream of so many samples a second.
    pub fn new(rate: f64) -> Self {
        Self {
            envelope: 0.0,
            falls: (-1.0 / (RELEASE * rate.max(1.0))).exp(),
            seen: Seen::default(),
        }
    }

    /// Samples of a sound input, of full scale, made the volts they
    /// stand for where they lie. What is no number is silence.
    pub fn take(&mut self, samples: &mut [f64], full_scale: f64) {
        for sample in samples {
            if !sample.is_finite() {
                *sample = 0.0;
            }
            let size = sample.abs();
            if size > self.seen.in_peak {
                self.seen.in_peak = size;
            }
            if size >= CLIPPED {
                self.seen.in_clipped += 1;
            }
            *sample *= full_scale;
        }
    }

    /// Volts made samples of full scale where they lie, `scale` volts
    /// being full scale, and none of them over [`CEILING`]: a sample
    /// over it is brought to it at once, and what follows is turned
    /// down with it until the limiter has let go. What is no number is
    /// silence.
    pub fn give(&mut self, volts: &mut [f64], scale: f64) {
        let gain = 1.0 / scale;
        for volt in volts {
            let mut sample = *volt * gain;
            if !sample.is_finite() {
                // What is no number is as loud as can be, and silent.
                self.envelope = LOUDEST;
                sample = 0.0;
                self.seen.limited += 1;
            }
            sample = sample.clamp(-LOUDEST, LOUDEST);
            let size = sample.abs();
            self.envelope = (self.envelope * self.falls).max(size);
            if self.envelope > CEILING {
                sample *= CEILING / self.envelope;
                self.seen.limited += 1;
            }
            let size = sample.abs();
            if size > self.seen.out_peak {
                self.seen.out_peak = size;
            }
            *volt = sample;
        }
    }

    /// How loud the limiter takes what goes out to be now, of full
    /// scale; and it put back to where it was, for what goes out to go
    /// on from a place it was at before.
    pub fn envelope(&self) -> f64 {
        self.envelope
    }

    pub fn follow(&mut self, envelope: f64) {
        if envelope.is_finite() {
            self.envelope = envelope.clamp(0.0, LOUDEST);
        }
    }

    /// What was seen since this was last asked.
    pub fn read(&mut self) -> Seen {
        std::mem::take(&mut self.seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A number from a seed: the same every time.
    fn noise(seed: &mut u64) -> f64 {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        #[allow(clippy::cast_precision_loss)]
        let unit = (*seed >> 11) as f64 / (1_u64 << 53) as f64;
        2.0 * unit - 1.0
    }

    #[test]
    fn what_is_under_the_ceiling_goes_out_as_it_is() {
        let mut ends = Ends::new(48_000.0);
        let mut seed = 7;
        let volts: Vec<f64> = (0..4800).map(|_| 0.8 * noise(&mut seed)).collect();
        let mut out = volts.clone();
        ends.give(&mut out, 1.0);
        assert_eq!(out, volts);
        let seen = ends.read();
        assert_eq!(seen.limited, 0);
        assert!(seen.out_peak > 0.7 && seen.out_peak <= 0.8);
        // And with another voltage for full scale, in proportion.
        let mut out = volts.clone();
        ends.give(&mut out, 4.0);
        for (out, volt) in out.iter().zip(&volts) {
            assert!((out - volt / 4.0).abs() < 1e-15);
        }
    }

    #[test]
    fn nothing_goes_out_over_the_ceiling_whatever_comes() {
        let mut ends = Ends::new(48_000.0);
        let mut seed = 1;
        // Noise of a hundred times full scale, steps, a constant, and
        // what is no number at all.
        let mut volts: Vec<f64> = (0..48_000).map(|_| 100.0 * noise(&mut seed)).collect();
        volts.extend([1e300, -1e300, f64::INFINITY, f64::NEG_INFINITY, f64::NAN]);
        volts.extend(std::iter::repeat_n(50.0, 1000));
        volts.extend(std::iter::repeat_n(-0.95, 1000));
        let mut out = volts.clone();
        ends.give(&mut out, 1.0);
        for (at, sample) in out.iter().enumerate() {
            assert!(sample.is_finite(), "{at}");
            assert!(sample.abs() <= CEILING + 1e-12, "{at}: {sample}");
        }
        assert!(ends.read().limited > 40_000);
        // A constant over the ceiling is held at it, not let through as
        // the limiter lets go.
        assert!((out[48_000 + 5 + 999] - CEILING).abs() < 1e-9);
    }

    #[test]
    fn the_limiter_lets_go_after_a_loud_sample() {
        let rate = 48_000.0;
        let mut ends = Ends::new(rate);
        let mut volts = vec![0.5; 48_000];
        volts[0] = 8.0;
        ends.give(&mut volts, 1.0);
        // The loud one is at the ceiling, and what follows it is turned
        // down by as much, then less and less.
        assert!((volts[0] - CEILING).abs() < 1e-12);
        assert!((volts[1] - 0.5 * CEILING / (8.0 * ends.falls)).abs() < 1e-12);
        const { assert!(8.0 < LOUDEST) };
        assert!(volts[1] < 0.06);
        // After RELEASE the envelope is 8 / e, so 0.5 is 0.5 CEILING e / 8.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let after = (RELEASE * rate) as usize;
        let should = 0.5 * CEILING * std::f64::consts::E / 8.0;
        assert!((volts[after] - should).abs() < 1e-3, "{}", volts[after]);
        // And once it is under the ceiling the sound is as it was:
        // 8 e^(-t / RELEASE) < CEILING from t = 0.22 s.
        assert!((volts[12_000] - 0.5).abs() < 1e-15);
        assert!(volts[9_000] < 0.5);
    }

    #[test]
    fn what_comes_in_is_made_volts_and_metered() {
        let mut ends = Ends::new(48_000.0);
        let mut samples = vec![0.25, -0.5, 1.0, -1.0, f64::NAN, 0.1];
        ends.take(&mut samples, 2.0);
        assert_eq!(samples, [0.5, -1.0, 2.0, -2.0, 0.0, 0.2]);
        let seen = ends.read();
        assert_eq!((seen.in_peak, seen.in_clipped), (1.0, 2));
        // Read, it starts again.
        assert_eq!(ends.read(), Seen::default());
    }
}
