//! Reading a frequency response.

/// Where a response is within so many decibels of its largest value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    /// The largest value and where it is.
    pub peak: f64,
    pub peak_at: f64,
    /// Where the response falls below the peak by the drop on the low
    /// side; `None` if it does not within the frequencies given.
    pub low: Option<f64>,
    pub high: Option<f64>,
}

/// Where, between two points of a response, it crosses a level: on a
/// straight line over the logarithm of the frequency.
fn crossing(f1: f64, db1: f64, f2: f64, db2: f64, level: f64) -> f64 {
    if db1 == db2 {
        return f1;
    }
    let along = (level - db1) / (db2 - db1);
    (f1.ln() + along * (f2.ln() - f1.ln())).exp()
}

/// The band around the largest value of `decibels` in which the response
/// stays within `drop` decibels of it. `None` for an empty response.
pub fn band(frequencies: &[f64], decibels: &[f64], drop: f64) -> Option<Band> {
    let count = frequencies.len().min(decibels.len());
    let at = (0..count).max_by(|a, b| decibels[*a].total_cmp(&decibels[*b]))?;
    let level = decibels[at] - drop;
    let low = (0..at).rev().find(|n| decibels[*n] < level).map(|n| {
        crossing(
            frequencies[n],
            decibels[n],
            frequencies[n + 1],
            decibels[n + 1],
            level,
        )
    });
    let high = (at + 1..count).find(|n| decibels[*n] < level).map(|n| {
        crossing(
            frequencies[n - 1],
            decibels[n - 1],
            frequencies[n],
            decibels[n],
            level,
        )
    });
    Some(Band {
        peak: decibels[at],
        peak_at: frequencies[at],
        low,
        high,
    })
}

/// The value of a response at a frequency, on a straight line over the
/// logarithm of the frequency between the points around it; the end
/// values outside them. `None` for an empty response.
pub fn at(frequencies: &[f64], values: &[f64], frequency: f64) -> Option<f64> {
    let count = frequencies.len().min(values.len());
    if count == 0 {
        return None;
    }
    let after = frequencies[..count].partition_point(|f| *f <= frequency);
    if after == 0 {
        return Some(values[0]);
    }
    if after == count {
        return Some(values[count - 1]);
    }
    let (f1, f2) = (frequencies[after - 1], frequencies[after]);
    let along = (frequency.ln() - f1.ln()) / (f2.ln() - f1.ln());
    Some(values[after - 1] + along * (values[after] - values[after - 1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A band-pass: a high-pass at 100 Hz and a low-pass at 10 kHz.
    fn band_pass(frequency: f64) -> f64 {
        let high = (frequency / 100.0) / (frequency / 100.0).hypot(1.0);
        let low = 1.0 / (frequency / 10_000.0).hypot(1.0);
        20.0 * (2.0 * high * low).log10()
    }

    #[test]
    fn the_corners_of_a_band_pass_are_found() {
        let frequencies: Vec<f64> = (0..=200).map(|n| 10f64.powf(f64::from(n) / 40.0)).collect();
        let decibels: Vec<f64> = frequencies.iter().map(|f| band_pass(*f)).collect();
        let found = band(&frequencies, &decibels, 3.0).unwrap();
        assert!((found.peak - 6.0).abs() < 0.1, "{found:?}");
        assert!((found.peak_at - 1000.0).abs() < 60.0);
        assert!((found.low.unwrap() / 100.0 - 1.0).abs() < 0.02, "{found:?}");
        assert!((found.high.unwrap() / 10_000.0 - 1.0).abs() < 0.02);
        assert!((at(&frequencies, &decibels, 1000.0).unwrap() - band_pass(1000.0)).abs() < 1e-3);
        assert_eq!(at(&frequencies, &decibels, 0.1), Some(decibels[0]));
    }

    #[test]
    fn a_corner_outside_the_sweep_is_not_made_up() {
        let frequencies: Vec<f64> = (0..=80)
            .map(|n| 1000.0 * 10f64.powf(f64::from(n) / 40.0))
            .collect();
        let decibels: Vec<f64> = frequencies.iter().map(|f| band_pass(*f)).collect();
        let found = band(&frequencies, &decibels, 3.0).unwrap();
        assert_eq!(found.low, None);
        assert!(found.high.is_some());
        assert_eq!(band(&[], &[], 3.0), None);
        assert_eq!(at(&[], &[], 1.0), None);
    }
}
