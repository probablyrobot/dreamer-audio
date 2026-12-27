//! Oversampling: a model that steps twice, four or eight times a sample
//! is given its input through a filter that doubles the rate, once for
//! each doubling, and its output is brought back through the same
//! filters. Each is a half-band filter, a sinc under Kaiser's window:
//! every other tap of one is nothing, so the samples that were there
//! go through as they are and only the ones between are worked out.
//!
//! The first doubling has the narrow gap between the highest sound and
//! its image to work in, and is the long one; the later ones have a
//! wide gap and are short.

use core::f64::consts::PI;

/// How many taps a side each doubling's filter has that are not
/// nothing, the nearest the sound first.
const TAPS: [usize; 3] = [16, 6, 4];
/// What the window is asked to keep out, in decibels.
const KEPT_OUT: f64 = 90.0;

/// The modified Bessel function of the first kind and order nothing.
fn bessel(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..60 {
        #[allow(clippy::cast_precision_loss)]
        let k = k as f64;
        term *= (x / (2.0 * k)) * (x / (2.0 * k));
        sum += term;
        if term < 1e-18 * sum {
            break;
        }
    }
    sum
}

/// One doubling of the rate, and the halving that undoes it.
#[derive(Debug, Clone)]
pub struct Half {
    /// The taps one, three, five and so on from the middle one, which
    /// is a half.
    taps: Vec<f64>,
    /// The last samples in at the lower rate, the oldest first.
    low: Vec<f64>,
    /// The last samples back at the higher rate, the oldest first.
    high: Vec<f64>,
    /// Samples held at the lower rate on the way out, so that what all
    /// the doublings take together is a whole number of the sound's
    /// samples.
    wait: Vec<f64>,
    level: usize,
}

impl Half {
    /// The doubling that is `level` doublings from the sound.
    pub fn new(level: usize) -> Self {
        let count = TAPS[level.min(TAPS.len() - 1)];
        let middle = 2 * count - 1;
        let beta = 0.1102 * (KEPT_OUT - 8.7);
        #[allow(clippy::cast_precision_loss)]
        let mut taps: Vec<f64> = (0..count)
            .map(|j| {
                let k = (2 * j + 1) as f64;
                let window = bessel(beta * (1.0 - (k / middle as f64).powi(2)).max(0.0).sqrt())
                    / bessel(beta);
                0.5 * (PI * k / 2.0).sin() / (PI * k / 2.0) * window
            })
            .collect();
        // A steady voltage goes through as it is: the taps either side
        // come to a quarter.
        let sum: f64 = taps.iter().sum();
        taps.iter_mut().for_each(|tap| *tap *= 0.25 / sum);
        // What this doubling takes, there and back, is `middle` of its
        // lower rate's samples, of which there are two to the `level`
        // in one of the sound's.
        let every = 1_usize << level;
        let wait = (every - middle % every) % every;
        Self {
            taps,
            low: vec![0.0; 2 * count],
            high: vec![0.0; 4 * count - 1],
            wait: vec![0.0; wait],
            level,
        }
    }

    /// Forgets what has gone through.
    pub fn clear(&mut self) {
        self.low.fill(0.0);
        self.high.fill(0.0);
        self.wait.fill(0.0);
    }

    /// What it takes there and back, in the sound's samples. Only all
    /// the doublings together take a whole number.
    pub fn delay(&self) -> usize {
        (2 * self.taps.len() - 1 + self.wait.len()) >> self.level
    }

    /// A sample in at the lower rate, two out at the higher.
    pub fn up(&mut self, x: f64) -> (f64, f64) {
        let count = self.taps.len();
        self.low.copy_within(1.., 0);
        self.low[2 * count - 1] = x;
        let mut between = 0.0;
        for (j, tap) in self.taps.iter().enumerate() {
            between += 2.0 * tap * (self.low[count - 1 - j] + self.low[count + j]);
        }
        (self.low[count - 1], between)
    }

    /// Two samples in at the higher rate, one out at the lower.
    pub fn down(&mut self, first: f64, second: f64) -> f64 {
        let count = self.taps.len();
        let length = self.high.len();
        self.high.copy_within(2.., 0);
        self.high[length - 2] = first;
        self.high[length - 1] = second;
        let middle = 2 * count - 1;
        let mut out = 0.5 * self.high[middle];
        for (j, tap) in self.taps.iter().enumerate() {
            out += tap * (self.high[middle - (2 * j + 1)] + self.high[middle + 2 * j + 1]);
        }
        if self.wait.is_empty() {
            return out;
        }
        let held = self.wait[0];
        self.wait.copy_within(1.., 0);
        let last = self.wait.len() - 1;
        self.wait[last] = out;
        held
    }

    /// How many times larger a sine comes out for having gone through
    /// it both ways: `frequency` is a share of the sound's rate.
    pub fn gain(&self, frequency: f64) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let angle = 2.0 * PI * frequency / (2_usize << self.level) as f64;
        #[allow(clippy::cast_precision_loss)]
        let once = 0.5
            + 2.0
                * self
                    .taps
                    .iter()
                    .enumerate()
                    .map(|(j, tap)| tap * ((2 * j + 1) as f64 * angle).cos())
                    .sum::<f64>();
        once * once
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sine through all the doublings and back, with nothing done to
    /// it between: how many times larger it comes out.
    fn through(halves: &mut [Half], frequency: f64) -> f64 {
        fn pass(halves: &mut [Half], x: f64) -> f64 {
            let Some((first, rest)) = halves.split_first_mut() else {
                return x;
            };
            let (a, b) = first.up(x);
            let (a, b) = (pass(rest, a), pass(rest, b));
            first.down(a, b)
        }
        let (mut sum_in, mut sum_out) = (0.0, 0.0);
        for n in 0..4000 {
            let x = (2.0 * PI * frequency * f64::from(n)).sin();
            let y = pass(halves, x);
            if n >= 2000 {
                sum_in += x * x;
                sum_out += y * y;
            }
        }
        (sum_out / sum_in).sqrt()
    }

    #[test]
    fn a_sound_goes_through_as_it_is_and_late_by_a_whole_number_of_samples() {
        for (doublings, late) in [(1, 31), (2, 37), (3, 39)] {
            let mut halves: Vec<Half> = (0..doublings).map(Half::new).collect();
            assert_eq!(halves.iter().map(Half::delay).sum::<usize>(), late);
            // A click comes out a click, that many samples later.
            let mut out = Vec::new();
            for n in 0..80 {
                let x = f64::from(u8::from(n == 0));
                fn pass(halves: &mut [Half], x: f64) -> f64 {
                    let Some((first, rest)) = halves.split_first_mut() else {
                        return x;
                    };
                    let (a, b) = first.up(x);
                    let (a, b) = (pass(rest, a), pass(rest, b));
                    first.down(a, b)
                }
                out.push(pass(&mut halves, x));
            }
            let most = out
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap();
            assert_eq!(most.0, late, "{doublings} doublings");
            // Up to 0.4 of the rate (19.2 kHz at 48 kHz) it is within a
            // hundredth of a decibel, and says so itself.
            for frequency in [0.001, 0.1, 0.25, 0.4] {
                halves.iter_mut().for_each(Half::clear);
                let gain = through(&mut halves, frequency);
                let said: f64 = halves.iter().map(|half| half.gain(frequency)).product();
                assert!(
                    (20.0 * gain.log10()).abs() < 0.01,
                    "{doublings} doublings at {frequency}: {gain}"
                );
                assert!((gain - said).abs() < 1e-4, "{gain} and said {said}");
            }
        }
    }

    #[test]
    fn what_lies_above_the_sound_is_kept_out() {
        // A sine at three quarters of the doubled rate's half would come
        // back as one at a quarter of the sound's rate: the halving
        // keeps it out by 80 dB.
        let mut half = Half::new(0);
        let (mut sum_in, mut sum_out) = (0.0, 0.0);
        for n in 0..4000 {
            // 0.35 of the doubled rate: above the sound's half, 0.25.
            let a = (2.0 * PI * 0.35 * f64::from(2 * n)).sin();
            let b = (2.0 * PI * 0.35 * f64::from(2 * n + 1)).sin();
            let y = half.down(a, b);
            if n >= 2000 {
                sum_in += (a * a + b * b) / 2.0;
                sum_out += y * y;
            }
        }
        let kept_out = 10.0 * (sum_out / sum_in).log10();
        assert!(kept_out < -80.0, "{kept_out} dB");
    }
}
