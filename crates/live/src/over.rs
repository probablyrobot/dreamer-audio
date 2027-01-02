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
/// nothing, the nearest the sound first. The first is the least it
/// has: it has as many more as its rate asks ([`taps_at`]). A doubling
/// beyond the third is as long as the third, the sound being a still
/// smaller share of its rate.
const TAPS: [usize; 3] = [16, 6, 4];
/// What the window is asked to keep out, in decibels.
const KEPT_OUT: f64 = 90.0;
/// Up to what frequency a sound goes through the first doubling and
/// back as it is, in hertz, whatever its rate: the top of the band a
/// model is judged in.
pub const FLAT_TO: f64 = 20_000.0;
/// Within how much it goes through one way, in decibels. Ours. A
/// half-band filter keeps out what would fold back onto a frequency by
/// as much as it lets that frequency through: within a hundredth of a
/// decibel is some 60 dB kept out.
pub const FLAT: f64 = 0.01;
/// The most taps a side the first doubling has. Ours: a rate so near
/// twice [`FLAT_TO`] that more would be needed is not flat to it, and
/// whoever compiles for the engine does not take such a rate.
const MOST: usize = 64;

/// The taps one, three, five and so on from the middle one of a
/// half-band filter with so many a side: a sinc under Kaiser's window.
fn taps_of(count: usize) -> Vec<f64> {
    let middle = 2 * count - 1;
    let beta = 0.1102 * (KEPT_OUT - 8.7);
    #[allow(clippy::cast_precision_loss)]
    let mut taps: Vec<f64> = (0..count)
        .map(|j| {
            let k = (2 * j + 1) as f64;
            let window =
                bessel(beta * (1.0 - (k / middle as f64).powi(2)).max(0.0).sqrt()) / bessel(beta);
            0.5 * (PI * k / 2.0).sin() / (PI * k / 2.0) * window
        })
        .collect();
    // A steady voltage goes through as it is: the taps either side
    // come to a quarter.
    let sum: f64 = taps.iter().sum();
    taps.iter_mut().for_each(|tap| *tap *= 0.25 / sum);
    taps
}

/// How many times larger a sine comes out of a filter of those taps one
/// way: `angle` is its frequency in radians a sample of the higher
/// rate.
fn once(taps: &[f64], angle: f64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let sides: f64 = taps
        .iter()
        .enumerate()
        .map(|(j, tap)| tap * ((2 * j + 1) as f64 * angle).cos())
        .sum();
    0.5 + 2.0 * sides
}

/// How many taps a side the first doubling has for a sound at a rate:
/// the fewest, from [`TAPS`]' on, with which everything up to
/// [`FLAT_TO`] goes through within [`FLAT`], and [`MOST`] at most.
///
/// It was sixteen whatever the rate, which is flat to 20 kHz at 48 kHz
/// and at every rate above, and is not at 44.1 kHz, where 20 kHz is
/// nearer half the rate: a model that stepped more than once there lost
/// 0.55 dB at 20 kHz each way and let 24 kHz fold back only 23 dB down.
/// At 44.1 kHz it is twenty-eight.
fn taps_at(rate: f64) -> usize {
    let share = if rate.is_finite() && rate > 0.0 {
        (FLAT_TO / rate).min(0.5)
    } else {
        return TAPS[0];
    };
    (TAPS[0]..MOST)
        .find(|count| {
            let taps = taps_of(*count);
            (1..=64).all(|step| {
                let angle = PI * share * f64::from(step) / 64.0;
                (20.0 * once(&taps, angle).abs().log10()).abs() <= FLAT
            })
        })
        .unwrap_or(MOST)
}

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
    /// The doubling that is `level` doublings from a sound at `rate`
    /// samples a second. Only the first is as long as the rate asks:
    /// the later ones have the same gap to work in at any rate, the
    /// sound being under a quarter of theirs.
    pub fn new(level: usize, rate: f64) -> Self {
        let count = if level == 0 {
            taps_at(rate)
        } else {
            TAPS[level.min(TAPS.len() - 1)]
        };
        let middle = 2 * count - 1;
        let taps = taps_of(count);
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
        let once = once(&self.taps, angle);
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
        for (doublings, late) in [(1, 31), (2, 37), (3, 39), (4, 40)] {
            let mut halves: Vec<Half> = (0..doublings)
                .map(|level| Half::new(level, 48_000.0))
                .collect();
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

    /// At any rate a sound goes through the doublings and back as it is
    /// up to 20 kHz, and what would fold back onto it there is kept
    /// out. The first filter was sixteen taps a side whatever the rate,
    /// a figure of 48 kHz: at 44.1 kHz a 20 kHz sine came back 1.1 dB
    /// down, and one at 24.1 kHz folded onto 20 kHz only 24 dB down.
    #[test]
    fn a_sound_goes_through_as_it_is_up_to_20_khz_at_any_rate() {
        // As many taps as the rate asks: more than it had at 44.1 kHz,
        // and what it had from 48 kHz on.
        assert_eq!(taps_at(44_100.0), 28);
        for rate in [48_000.0, 50_000.0, 96_000.0, 768_000.0] {
            assert_eq!(taps_at(rate), 16, "{rate}");
        }
        // No rate asks for more than the most, or stops this.
        assert_eq!(taps_at(40_500.0), MOST);
        assert_eq!(taps_at(f64::NAN), 16);
        for rate in [
            44_100.0, 48_000.0, 50_000.0, 64_000.0, 88_200.0, 96_000.0, 192_000.0, 352_800.0,
            768_000.0,
        ] {
            for doublings in 1..=4 {
                let mut halves: Vec<Half> =
                    (0..doublings).map(|level| Half::new(level, rate)).collect();
                // What it takes is a whole number of samples.
                let late: usize = halves.iter().map(Half::delay).sum();
                fn pass(halves: &mut [Half], x: f64) -> f64 {
                    let Some((first, rest)) = halves.split_first_mut() else {
                        return x;
                    };
                    let (a, b) = first.up(x);
                    let (a, b) = (pass(rest, a), pass(rest, b));
                    first.down(a, b)
                }
                let mut most = (0, 0.0_f64);
                for n in 0..2 * late + 2 {
                    let y = pass(&mut halves, f64::from(u8::from(n == 0)));
                    if y.abs() > most.1 {
                        most = (n, y.abs());
                    }
                }
                assert_eq!(most.0, late, "{rate} Hz, {doublings} doublings");
                for hertz in [1000.0, 10_000.0, 18_000.0, 19_000.0, FLAT_TO] {
                    halves.iter_mut().for_each(Half::clear);
                    // Over a hundredth of a second, which is a whole
                    // number of cycles of each and of samples at each
                    // rate.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let whole = (rate / 100.0) as u32;
                    let (mut sum_in, mut sum_out) = (0.0, 0.0);
                    for n in 0..2000 + whole {
                        let x = (2.0 * PI * hertz / rate * f64::from(n)).sin();
                        let y = pass(&mut halves, x);
                        if n >= 2000 {
                            sum_in += x * x;
                            sum_out += y * y;
                        }
                    }
                    let gain = 10.0 * (sum_out / sum_in).log10();
                    assert!(
                        gain.abs() < 0.03,
                        "{rate} Hz, {doublings} doublings, {hertz} Hz: {gain} dB"
                    );
                }
            }
            // A sine as far above half the rate as 20 kHz is below it
            // would come back at 20 kHz: the halving keeps it out.
            let mut half = Half::new(0, rate);
            let share = (rate - FLAT_TO) / (2.0 * rate);
            let (mut sum_in, mut sum_out) = (0.0, 0.0);
            for n in 0..4000 {
                let a = (2.0 * PI * share * f64::from(2 * n)).sin();
                let b = (2.0 * PI * share * f64::from(2 * n + 1)).sin();
                let y = half.down(a, b);
                if n >= 2000 {
                    sum_in += (a * a + b * b) / 2.0;
                    sum_out += y * y;
                }
            }
            let kept_out = 10.0 * (sum_out / sum_in).log10();
            assert!(kept_out < -55.0, "{rate} Hz: {kept_out} dB");
        }
    }

    #[test]
    fn what_lies_above_the_sound_is_kept_out() {
        // A sine at three quarters of the doubled rate's half would come
        // back as one at a quarter of the sound's rate: the halving
        // keeps it out by 80 dB.
        let mut half = Half::new(0, 48_000.0);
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
