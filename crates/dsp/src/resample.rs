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
}
