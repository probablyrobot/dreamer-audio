//! Samples at even steps from samples at uneven ones, which is what a
//! circuit simulator gives: it steps as finely as the circuit needs.

/// The value at `time` of the cubic through four points.
fn cubic(times: &[f64], values: &[f64], time: f64) -> f64 {
    let mut sum = 0.0;
    for i in 0..times.len() {
        let mut term = values[i];
        for j in 0..times.len() {
            if i != j {
                term *= (time - times[j]) / (times[i] - times[j]);
            }
        }
        sum += term;
    }
    sum
}

/// `count` samples from `start`, `rate` to the second, of a signal known
/// at `times`, which must rise. Between its points the signal is taken to
/// follow the cubic through the four nearest; before the first and after
/// the last it holds their values.
pub fn uniform(times: &[f64], values: &[f64], start: f64, rate: f64, count: usize) -> Vec<f64> {
    let known = times.len().min(values.len());
    let mut out = Vec::with_capacity(count);
    if known == 0 {
        out.resize(count, 0.0);
        return out;
    }
    // The first known point after the time asked for.
    let mut after = 0;
    for n in 0..count {
        let time = start + n as f64 / rate;
        while after < known && times[after] <= time {
            after += 1;
        }
        let value = if after == 0 {
            values[0]
        } else if after == known {
            values[known - 1]
        } else if known < 4 {
            // A straight line between the two around it.
            let (a, b) = (after - 1, after);
            values[a] + (values[b] - values[a]) * (time - times[a]) / (times[b] - times[a])
        } else {
            let first = after.saturating_sub(2).min(known - 4);
            cubic(&times[first..first + 4], &values[first..first + 4], time)
        };
        out.push(value);
    }
    out
}

/// The modified Bessel function of the first kind and order nothing.
fn bessel(x: f64) -> f64 {
    let quarter = x * x / 4.0;
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..60 {
        term *= quarter / f64::from(k * k);
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// How many of the slower rate's samples the filter reaches to either
/// side, and how sharp its window is: with these, what is beyond half the
/// slower rate is 100 dB down, and what is under 0.45 of it is untouched.
const REACH: f64 = 64.0;
const SHAPE: f64 = 10.06;
/// Where the filter is half way down, as a part of the slower rate.
const CUTOFF: f64 = 0.475;

/// How many samples are made between two looks at whether they are
/// still wanted: some milliseconds of work.
const BETWEEN_LOOKS: usize = 256;

/// Evenly spaced samples at one rate as samples at another: the same
/// signal, less whatever the new rate cannot hold. Before and after the
/// samples there is taken to be nothing.
pub fn to_rate(samples: &[f64], from: f64, to: f64) -> Vec<f64> {
    to_rate_while(samples, from, to, || true).unwrap_or_default()
}

/// [`to_rate`], for as long as `wanted` says so: seconds of sound take
/// seconds to bring to another rate, and whoever asked may have given
/// up by then. `wanted` is asked every few milliseconds of the work,
/// and there is nothing once it has said no.
pub fn to_rate_while(
    samples: &[f64],
    from: f64,
    to: f64,
    mut wanted: impl FnMut() -> bool,
) -> Option<Vec<f64>> {
    if samples.is_empty() || from <= 0.0 || to <= 0.0 {
        return Some(Vec::new());
    }
    if from == to {
        // The same rate holds all of it.
        return Some(samples.to_vec());
    }
    // In the input's samples: the filter passes up to `pass` of a cycle a
    // sample, and reaches `reach` samples either way.
    let pass = 2.0 * CUTOFF * (to / from).min(1.0);
    let reach = REACH / (to / from).min(1.0);
    let window = bessel(SHAPE);
    let count = (samples.len() as f64 * to / from).round() as usize;
    (0..count)
        .map(|n| {
            if n % BETWEEN_LOOKS == 0 && !wanted() {
                return None;
            }
            let at = n as f64 * from / to;
            let first = ((at - reach).ceil().max(0.0)) as usize;
            let last = ((at + reach).floor() as usize).min(samples.len() - 1);
            let mut sum = 0.0;
            for (k, sample) in samples.iter().enumerate().take(last + 1).skip(first) {
                let away = at - k as f64;
                let turn = std::f64::consts::PI * pass * away;
                let sinc = if turn.abs() < 1e-12 {
                    1.0
                } else {
                    turn.sin() / turn
                };
                let along = away / reach;
                let weight = bessel(SHAPE * (1.0 - along * along).max(0.0).sqrt()) / window;
                sum += sample * pass * sinc * weight;
            }
            Some(sum)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_at_uneven_steps_comes_back_even() {
        // Steps that vary from 4 to 12 microseconds.
        let mut times = vec![0.0];
        let mut n = 0u32;
        while *times.last().unwrap() < 0.011 {
            n += 1;
            times.push(times.last().unwrap() + 4e-6 + 8e-6 * f64::from(n * 7919 % 100) / 100.0);
        }
        let sine = |time: f64| (std::f64::consts::TAU * 1000.0 * time).sin();
        let values: Vec<f64> = times.iter().map(|time| sine(*time)).collect();
        let even = uniform(&times, &values, 0.0, 96_000.0, 960);
        for (n, value) in even.iter().enumerate() {
            let exact = sine(n as f64 / 96_000.0);
            assert!((value - exact).abs() < 1e-6, "{n}: {value} for {exact}");
        }
    }

    #[test]
    fn the_ends_hold_and_few_points_are_joined_by_lines() {
        let even = uniform(&[1.0, 2.0, 3.0], &[10.0, 20.0, 40.0], 0.0, 2.0, 9);
        assert_eq!(even, [10.0, 10.0, 10.0, 15.0, 20.0, 30.0, 40.0, 40.0, 40.0]);
        assert_eq!(uniform(&[], &[], 0.0, 1.0, 2), [0.0, 0.0]);
    }
    #[test]
    fn a_tone_keeps_its_shape_at_another_rate() {
        use std::f64::consts::TAU;
        let sine = |frequency: f64, rate: f64, n: usize| (TAU * frequency * n as f64 / rate).sin();
        for (from, to) in [
            (48_000.0, 44_100.0),
            (44_100.0, 96_000.0),
            (96_000.0, 48_000.0),
        ] {
            let samples: Vec<f64> = (0..4800).map(|n| sine(1000.0, from, n)).collect();
            let found = to_rate(&samples, from, to);
            assert_eq!(found.len(), (4800.0 * to / from).round() as usize);
            // Away from the ends, where the nothing before and after
            // would show, it is the same sine.
            let edge = (200.0 * to / from) as usize;
            for (n, value) in found.iter().enumerate().take(found.len() - edge).skip(edge) {
                let exact = sine(1000.0, to, n);
                assert!(
                    (value - exact).abs() < 1e-5,
                    "{from} to {to}, {n}: {value} for {exact}"
                );
            }
        }
        assert_eq!(to_rate(&[1.0, 2.0], 48_000.0, 48_000.0), [1.0, 2.0]);
        assert!(to_rate(&[], 48_000.0, 44_100.0).is_empty());
    }

    #[test]
    fn samples_nobody_wants_any_more_are_not_made() {
        let samples: Vec<f64> = (0..4800).map(|n| f64::from(n % 7)).collect();
        // Wanted all the way, they are the ones made without asking.
        assert_eq!(
            to_rate_while(&samples, 48_000.0, 96_000.0, || true),
            Some(to_rate(&samples, 48_000.0, 96_000.0))
        );
        // Given up at the third look: there is nothing, and it was not
        // asked again.
        let mut looks = 0;
        let found = to_rate_while(&samples, 48_000.0, 96_000.0, || {
            looks += 1;
            looks < 3
        });
        assert_eq!((found, looks), (None, 3));
    }

    #[test]
    fn what_the_new_rate_cannot_hold_is_taken_out_not_folded_back() {
        use std::f64::consts::TAU;
        // 1 kHz, and 30 kHz as loud: at 48 kHz the second would fold back
        // to 18 kHz.
        let from = 96_000.0;
        let samples: Vec<f64> = (0..19_200)
            .map(|n| {
                let time = f64::from(n) / from;
                (TAU * 1000.0 * time).sin() + (TAU * 30_000.0 * time).sin()
            })
            .collect();
        let found = to_rate(&samples, from, 48_000.0);
        let middle = &found[2400..7200];
        let (kept, _) = crate::tone::component(middle, 48_000.0, 1000.0);
        let (folded, _) = crate::tone::component(middle, 48_000.0, 18_000.0);
        assert!((kept - 1.0).abs() < 1e-5, "{kept}");
        assert!(folded < 1e-5, "{folded}");
        // And up to 19 kHz comes through at 44.1 kHz within a hundredth
        // of a decibel.
        let high: Vec<f64> = (0..9600)
            .map(|n| (TAU * 19_000.0 * f64::from(n) / 48_000.0).sin())
            .collect();
        let found = to_rate(&high, 48_000.0, 44_100.0);
        let (kept, _) = crate::tone::component(&found[2205..6615], 44_100.0, 19_000.0);
        assert!((20.0 * kept.log10()).abs() < 0.01, "{kept}");
    }
}
