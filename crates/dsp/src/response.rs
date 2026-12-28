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

/// An angle of a response at a frequency, in degrees from -180 to 180,
/// where `degrees` are angles that wrap there, as a phase is given. It
/// goes the short way round between the points around the frequency: an
/// inverting stage at 179° on one side and -179° on the other is at 180°
/// between them, where a straight line through the two numbers would
/// say 0°. Otherwise as [`at`].
pub fn angle_at(frequencies: &[f64], degrees: &[f64], frequency: f64) -> Option<f64> {
    let count = frequencies.len().min(degrees.len());
    if count == 0 {
        return None;
    }
    let after = frequencies[..count].partition_point(|f| *f <= frequency);
    if after == 0 {
        return Some(degrees[0]);
    }
    if after == count {
        return Some(degrees[count - 1]);
    }
    let (f1, f2) = (frequencies[after - 1], frequencies[after]);
    let along = (frequency.ln() - f1.ln()) / (f2.ln() - f1.ln());
    let turn = (degrees[after] - degrees[after - 1]).rem_euclid(360.0);
    let short = if turn > 180.0 { turn - 360.0 } else { turn };
    let angle = (degrees[after - 1] + along * short + 180.0).rem_euclid(360.0) - 180.0;
    // -180 and 180 are one angle; the upper one is the one written.
    Some(if angle == -180.0 { 180.0 } else { angle })
}

/// What lies between two marks on a curve, each a place along it and
/// the curve's value there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Between {
    /// How far apart the marks are along the axis.
    pub across: f64,
    /// How much the curve changed from the first to the second.
    pub change: f64,
    /// How many octaves apart they are, when the axis is a frequency;
    /// not a number unless both are above zero.
    pub octaves: f64,
    /// One over how far apart they are: the frequency of something that
    /// repeats once between two marks in time. Not a number for marks
    /// at the same place.
    pub rate: f64,
}

/// What lies between a mark at `from` and one at `to`, each `[place,
/// value]`.
pub fn between(from: [f64; 2], to: [f64; 2]) -> Between {
    let across = to[0] - from[0];
    Between {
        across,
        change: to[1] - from[1],
        octaves: if from[0] > 0.0 && to[0] > 0.0 {
            (to[0] / from[0]).log2()
        } else {
            f64::NAN
        },
        rate: if across == 0.0 {
            f64::NAN
        } else {
            1.0 / across.abs()
        },
    }
}

/// Phases in radians along a sweep, with the whole turns put back: each
/// is brought to within half a turn of the one before.
pub fn unwrapped(phases: &[f64]) -> Vec<f64> {
    use std::f64::consts::TAU;
    let mut out = Vec::with_capacity(phases.len());
    let mut turns = 0.0;
    for (n, phase) in phases.iter().enumerate() {
        if n > 0 {
            let step = phase - phases[n - 1];
            turns -= (step / TAU).round() * TAU;
        }
        out.push(phase + turns);
    }
    out
}

/// Phases along a sweep with the whole turns put back, as [`unwrapped`],
/// and the whole of it turned so that the phase at `anchor` is as it was
/// given: for drawing a phase that was wrapped as one line, through the
/// value it has where it matters.
pub fn unwrapped_about(phases: &[f64], anchor: usize) -> Vec<f64> {
    let mut whole = unwrapped(phases);
    if let (Some(given), Some(found)) = (phases.get(anchor), whole.get(anchor)) {
        let turned = given - found;
        for phase in &mut whole {
            *phase += turned;
        }
    }
    whole
}

/// How long each frequency takes to come through, in seconds: how fast
/// the phase (in radians, wrapped or not) falls as the frequency rises.
/// A pure delay gives the same at every frequency. Adjacent points must
/// be less than half a turn apart.
pub fn group_delay(frequencies: &[f64], phases: &[f64]) -> Vec<f64> {
    use std::f64::consts::TAU;
    let count = frequencies.len().min(phases.len());
    let phases = unwrapped(&phases[..count]);
    (0..count)
        .map(|n| {
            let (before, after) = (n.saturating_sub(1), (n + 1).min(count - 1));
            if before == after {
                return 0.0;
            }
            -(phases[after] - phases[before]) / (TAU * (frequencies[after] - frequencies[before]))
        })
        .collect()
}

/// What a circuit did to a signal, frequency by frequency.
#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub frequencies: Vec<f64>,
    /// The gain at each, in decibels.
    pub gain: Vec<f64>,
    /// The phase at each, in radians, from -π to π.
    pub phase: Vec<f64>,
}

/// The response of whatever turned `input` into `output`, at each of
/// `frequencies`, from a signal that holds them all: a sweep, or noise.
/// Each is read over a band `octaves` wide about it (a twelfth is a
/// usual choice), which steadies it; a response that turns within that
/// band is smoothed by as much. The output is taken to hold nothing but
/// what the input made: noise of its own reads as gain. A frequency the input does not hold
/// reads as whatever the arithmetic leaves, so ask only within the sweep.
pub fn of_signal(
    input: &[f64],
    output: &[f64],
    rate: f64,
    frequencies: &[f64],
    octaves: f64,
) -> Response {
    use crate::fft::{Complex, fft};
    let size = input.len().max(output.len()).max(2).next_power_of_two();
    let transformed = |samples: &[f64]| {
        let mut data = vec![Complex::ZERO; size];
        for (slot, sample) in data.iter_mut().zip(samples) {
            slot.re = *sample;
        }
        fft(&mut data);
        data
    };
    let (x, y) = (transformed(input), transformed(output));
    let bin = rate / size as f64;
    let half = 2f64.powf(octaves.max(0.0) / 2.0);
    let mut response = Response {
        frequencies: frequencies.to_vec(),
        gain: Vec::with_capacity(frequencies.len()),
        phase: Vec::with_capacity(frequencies.len()),
    };
    for frequency in frequencies {
        let nearest = ((frequency / bin).round() as usize).clamp(1, size / 2);
        let low = ((frequency / half / bin).ceil() as usize).clamp(1, nearest);
        let high = ((frequency * half / bin).floor() as usize).clamp(nearest, size / 2);
        // The gain is the power that came out over the power that went
        // in; the phase is that of the two taken together. A mean of the
        // ratio itself would lose gain to any delay, whose phase turns
        // across the band.
        let (mut cross, mut went_in, mut came_out) = (Complex::ZERO, 0.0, 0.0);
        for k in low..=high {
            cross = cross.plus(y[k].times(x[k].conjugate()));
            went_in += x[k].re * x[k].re + x[k].im * x[k].im;
            came_out += y[k].re * y[k].re + y[k].im * y[k].im;
        }
        let gain = if went_in > 0.0 {
            (came_out / went_in).sqrt()
        } else {
            0.0
        };
        response.gain.push(crate::decibels(gain));
        response.phase.push(cross.angle());
    }
    response
}

/// What one logarithmic sweep found of a circuit: its gain, and how
/// much of each harmonic it made, against the frequency that made it.
#[derive(Debug, Clone, PartialEq)]
pub struct Swept {
    pub frequencies: Vec<f64>,
    /// The gain of the fundamental at each, in decibels.
    pub gain: Vec<f64>,
    /// How large the fundamental came out at each: its peak, in the
    /// output's own unit.
    pub fundamental: Vec<f64>,
    /// For the second harmonic, the third and so on: its size against
    /// the fundamental's, as a ratio, when the sweep was at each
    /// frequency. `None` where the harmonic lies above what the sweep
    /// reached, where it cannot be told.
    pub harmonics: Vec<Vec<Option<f64>>>,
}

impl Swept {
    /// The harmonics together against the fundamental at one of the
    /// frequencies, as a ratio, and how many of them could be told.
    pub fn thd(&self, at: usize) -> (f64, usize) {
        let known: Vec<f64> = self
            .harmonics
            .iter()
            .filter_map(|order| order.get(at).copied().flatten())
            .collect();
        (
            known.iter().map(|level| level * level).sum::<f64>().sqrt(),
            known.len(),
        )
    }
}

/// The gain and the harmonics up to `orders` of whatever turned `input`
/// into `output`, at each of `frequencies`, when what drove it is the
/// logarithmic `sweep`, starting at the first sample (Farina's method).
/// Dividing what came out by the sweep gives the circuit's answer to an
/// impulse; because the sweep spends an equal time in each octave, what
/// the circuit made at twice the sweep's frequency looks like the sweep
/// come early by a fixed time, at three times by another, and so each
/// harmonic gives an answer of its own ahead of the true one, which is
/// cut out and read.
///
/// `input` is what the circuit's input saw, and the gain is against it.
/// It need not be the sweep itself: a source's own impedance may have
/// shaped it on the way. The harmonics are read against the sweep as it
/// was made, not against `input`, so that such shaping is not taken for
/// distortion; each is given against the fundamental that came out.
///
/// A harmonic is told only up to where the sweep stops, and nothing is
/// told in the third of an octave at each end of it, where it is coming
/// in and going out. The answers lie closer together as the order
/// rises: a circuit that rings for longer than a fifth of the time the
/// sweep takes to rise an octave blurs the higher ones into each other.
/// A slower sweep sets them further apart.
pub fn of_sweep(
    input: &[f64],
    output: &[f64],
    rate: f64,
    sweep: &crate::signal::Sweep,
    orders: usize,
    frequencies: &[f64],
) -> Swept {
    use crate::fft::{Complex, fft, inverse};
    use std::f64::consts::PI;
    let orders = orders.max(1);
    let size = (2 * input.len().max(output.len()).max(2)).next_power_of_two();
    let transformed = |samples: &[f64]| {
        let mut data = vec![Complex::ZERO; size];
        for (slot, sample) in data.iter_mut().zip(samples) {
            slot.re = *sample;
        }
        fft(&mut data);
        data
    };
    let (seen, y) = (transformed(input), transformed(output));
    let x = transformed(&sweep.samples(rate, 0.0));
    let bin = rate / size as f64;
    let (low, high) = (sweep.start.min(sweep.stop), sweep.start.max(sweep.stop));
    let third = 2f64.powf(1.0 / 3.0);
    // One within the sweep, nothing outside it, and a smooth way between
    // over the third of an octave inside each end.
    let within = |frequency: f64| -> f64 {
        if frequency <= low || frequency >= high {
            0.0
        } else if frequency < low * third {
            0.5 - 0.5 * (PI * (frequency / low).ln() / third.ln()).cos()
        } else if frequency > high / third {
            0.5 - 0.5 * (PI * (high / frequency).ln() / third.ln()).cos()
        } else {
            1.0
        }
    };
    let most = x
        .iter()
        .map(|value| value.re * value.re + value.im * value.im)
        .fold(0.0, f64::max);
    let mut answer = vec![Complex::ZERO; size];
    for k in 1..size / 2 {
        let power = x[k].re * x[k].re + x[k].im * x[k].im;
        let kept = within(k as f64 * bin);
        if kept == 0.0 || power <= most * 1e-14 {
            continue;
        }
        let value = y[k].times(x[k].conjugate()).scaled(kept / power);
        answer[k] = value;
        answer[size - k] = value.conjugate();
    }
    inverse(&mut answer);

    // How much earlier than the true answer each order's lies, in samples.
    let octave_time = sweep.seconds / (high / low).ln();
    let early = |order: usize| octave_time * (order as f64).ln() * rate;
    // An order's answer is taken from a quarter of the way back toward
    // the next order's, so that what rings ahead of it is kept, up to
    // where the order below is taken from.
    let from = |order: usize| -(early(order) + 0.25 * (early(order + 1) - early(order)));
    let spectra: Vec<Vec<Complex>> = (1..=orders)
        .map(|order| {
            let start = from(order);
            let end = if order == 1 {
                size as f64 / 2.0 + start
            } else {
                from(order - 1)
            };
            // It comes in over the quarter kept ahead of it, and goes
            // out over as long.
            let edge = (0.25 * (early(order + 1) - early(order))).max(1.0);
            let mut cut = vec![Complex::ZERO; size];
            let (first, last) = (start.ceil() as i64, end.floor() as i64);
            for at in first..last {
                let near = (at as f64 - start).min(end - at as f64);
                let gain = if near < edge {
                    0.5 - 0.5 * (PI * near / edge).cos()
                } else {
                    1.0
                };
                let index = at.rem_euclid(size as i64) as usize;
                cut[index].re = answer[index].re * gain;
            }
            fft(&mut cut);
            cut
        })
        .collect();
    let size_at = |order: usize, frequency: f64| -> f64 {
        let k = ((frequency / bin).round() as usize).clamp(1, size / 2 - 1);
        spectra[order - 1][k].size()
    };
    let told = |frequency: f64| frequency >= low * third && frequency <= high / third;
    let mut swept = Swept {
        frequencies: frequencies.to_vec(),
        gain: Vec::with_capacity(frequencies.len()),
        fundamental: Vec::with_capacity(frequencies.len()),
        harmonics: vec![Vec::with_capacity(frequencies.len()); orders - 1],
    };
    // How large the sweep as it was made is against what the input saw,
    // over a twelfth of an octave about a frequency.
    let power = |value: &Complex| value.re * value.re + value.im * value.im;
    let made_over_seen = |frequency: f64| -> f64 {
        let half = 2f64.powf(1.0 / 24.0);
        let nearest = ((frequency / bin).round() as usize).clamp(1, size / 2 - 1);
        let first = ((frequency / half / bin).ceil() as usize).clamp(1, nearest);
        let last = ((frequency * half / bin).floor() as usize).clamp(nearest, size / 2 - 1);
        let made: f64 = x[first..=last].iter().map(power).sum();
        let saw: f64 = seen[first..=last].iter().map(power).sum();
        if saw > 0.0 { (made / saw).sqrt() } else { 0.0 }
    };
    for frequency in frequencies {
        let fundamental = size_at(1, *frequency);
        swept.fundamental.push(fundamental);
        swept
            .gain
            .push(crate::decibels(fundamental * made_over_seen(*frequency)));
        for order in 2..=orders {
            let at = frequency * order as f64;
            let level = (told(*frequency) && told(at) && fundamental > 0.0)
                .then(|| size_at(order, at) / fundamental);
            swept.harmonics[order - 2].push(level);
        }
    }
    swept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_angle_between_two_points_goes_the_short_way_round() {
        let frequencies = [100.0, 1000.0];
        let half = (100.0_f64 * 1000.0).sqrt();
        // An inverting stage, a degree either side of half a turn.
        let found = angle_at(&frequencies, &[179.0, -179.0], half).unwrap();
        assert!((found - 180.0).abs() < 1e-9, "{found}");
        let found = angle_at(&frequencies, &[-179.0, 179.0], half).unwrap();
        assert!((found - 180.0).abs() < 1e-9, "{found}");
        // A quarter of the way, in the logarithm of the frequency.
        let quarter = 100.0 * 10.0_f64.powf(0.25);
        let found = angle_at(&frequencies, &[179.0, -179.0], quarter).unwrap();
        assert!((found - 179.5).abs() < 1e-9, "{found}");
        let found = angle_at(&frequencies, &[170.0, -170.0], 100.0 * 10.0_f64.powf(0.75)).unwrap();
        assert!((found + 175.0).abs() < 1e-9, "{found}");
        // Where nothing wraps it is the straight line `at` gives.
        for (one, other) in [(10.0, 50.0), (-120.0, -30.0), (90.0, -80.0)] {
            let angle = angle_at(&frequencies, &[one, other], half).unwrap();
            let line = at(&frequencies, &[one, other], half).unwrap();
            assert!((angle - line).abs() < 1e-9, "{one} {other}: {angle} {line}");
        }
        // The ends, and nothing.
        assert_eq!(angle_at(&frequencies, &[30.0, 60.0], 10.0), Some(30.0));
        assert_eq!(angle_at(&frequencies, &[30.0, 60.0], 1e4), Some(60.0));
        assert_eq!(angle_at(&[], &[], 1.0), None);
    }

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
    #[test]
    fn a_delay_and_a_low_pass_take_as_long_as_they_should() {
        use std::f64::consts::TAU;
        let frequencies: Vec<f64> = (0..=300)
            .map(|n| 10f64.powf(1.0 + f64::from(n) / 100.0))
            .collect();
        // A delay of a millisecond: the phase falls a turn each kilohertz,
        // and is given wrapped.
        let delayed: Vec<f64> = frequencies
            .iter()
            .map(|f| crate::fft::wrapped(-TAU * f * 1e-3))
            .collect();
        let whole = unwrapped(&delayed);
        assert!((whole[300] + TAU * 10.0).abs() < 1e-9, "{}", whole[300]);
        // About a point, it passes through that point's own value.
        let about = unwrapped_about(&delayed, 250);
        assert_eq!(about[250], delayed[250]);
        assert!((about[300] - about[0] - (whole[300] - whole[0])).abs() < 1e-9);
        assert!(unwrapped_about(&[], 3).is_empty());
        for delay in group_delay(&frequencies, &delayed) {
            assert!((delay - 1e-3).abs() < 1e-12, "{delay}");
        }
        // A first-order low-pass at 1 kHz: 1/(2π·1000) at low frequencies,
        // half of it at the corner, falling away above.
        let corner = 1000.0;
        let phases: Vec<f64> = frequencies.iter().map(|f| -(f / corner).atan()).collect();
        let found = group_delay(&frequencies, &phases);
        let exact = |f: f64| 1.0 / (TAU * corner) / (1.0 + (f / corner).powi(2));
        for (frequency, delay) in frequencies.iter().zip(&found).skip(1).take(298) {
            assert!(
                (delay / exact(*frequency) - 1.0).abs() < 2e-3,
                "{frequency}: {delay} for {}",
                exact(*frequency)
            );
        }
        assert!((found[200] / (0.5 / (TAU * corner)) - 1.0).abs() < 2e-3);
        assert_eq!(group_delay(&[100.0], &[0.3]), [0.0]);
        assert!(group_delay(&[], &[]).is_empty());
    }

    #[test]
    fn a_sweep_through_a_known_filter_reads_as_the_filter() {
        use crate::signal::Sweep;
        use std::f64::consts::TAU;
        let rate = 48_000.0;
        let input = Sweep {
            start: 20.0,
            stop: 20_000.0,
            seconds: 4.0,
        }
        .samples(rate, 0.02);
        // y[n] = a x[n] + (1 - a) y[n-1], delayed by five samples.
        let a = 0.2;
        let mut output = vec![0.0; input.len() + 5];
        let mut held = 0.0;
        for (n, sample) in input.iter().enumerate() {
            held = a * sample + (1.0 - a) * held;
            output[n + 5] = held;
        }
        let exact = |frequency: f64| {
            let turn = TAU * frequency / rate;
            // a / (1 - (1 - a) e^(-jω)), then e^(-5jω).
            let (re, im) = (1.0 - (1.0 - a) * turn.cos(), (1.0 - a) * turn.sin());
            (
                20.0 * (a / re.hypot(im)).log10(),
                crate::fft::wrapped(-im.atan2(re) - 5.0 * turn),
            )
        };
        let frequencies = [50.0, 200.0, 1000.0, 3000.0, 8000.0, 15_000.0];
        let found = of_signal(&input, &output, rate, &frequencies, 1.0 / 12.0);
        for (n, frequency) in frequencies.iter().enumerate() {
            let (gain, phase) = exact(*frequency);
            // Each is the mean over a twelfth of an octave, and a sweep
            // holds more of the lower half of any band than of the upper:
            // where the filter falls 6 dB an octave that reads 0.03 dB
            // high and a third of a degree early.
            assert!(
                (found.gain[n] - gain).abs() < 0.05,
                "{frequency}: {} for {gain}",
                found.gain[n]
            );
            let off = crate::fft::wrapped(found.phase[n] - phase).to_degrees();
            assert!(off.abs() < 0.5, "{frequency}: {off}°");
        }
        // Its -3 dB point is where the filter's is.
        let dense: Vec<f64> = (0..=120)
            .map(|n| 100.0 * 10f64.powf(f64::from(n) / 60.0))
            .collect();
        let swept = of_signal(&input, &output, rate, &dense, 1.0 / 12.0);
        let corner = band(&swept.frequencies, &swept.gain, 3.0)
            .unwrap()
            .high
            .unwrap();
        let made = band(
            &dense,
            &dense.iter().map(|f| exact(*f).0).collect::<Vec<f64>>(),
            3.0,
        )
        .unwrap()
        .high
        .unwrap();
        assert!((corner / made - 1.0).abs() < 2e-3, "{corner} for {made}");
        // Its group delay is the filter's and the five samples: nine
        // samples at the bottom, falling towards five at the top. Within a
        // tenth of a sample, the phase being read over bands.
        let delay = group_delay(&swept.frequencies, &swept.phase);
        let phases: Vec<f64> = dense.iter().map(|f| exact(*f).1).collect();
        let made = group_delay(&dense, &phases);
        for n in [5, 40, 80, 110] {
            assert!(
                ((delay[n] - made[n]) * rate).abs() < 0.1,
                "{}: {} for {}",
                dense[n],
                delay[n] * rate,
                made[n] * rate
            );
        }
        assert!((made[1] * rate - 9.0).abs() < 0.05 && made[110] * rate < 6.0);
    }

    /// Far above its corner a first-order low-pass falls 20 dB a decade,
    /// which is 20 log10(2) = 6.0206 dB an octave; marks on that slope
    /// an octave apart must read one octave and that fall. At 100 times
    /// the corner the slope differs from the limit by 4.3e-4 dB an
    /// octave, so a thousandth of a decibel is allowed.
    #[test]
    fn two_marks_an_octave_apart_on_a_first_order_slope_are_six_decibels_apart() {
        let corner = 100.0_f64;
        let gain = |f: f64| -10.0 * (1.0 + (f / corner).powi(2)).log10();
        let frequencies: Vec<f64> = (0..=400)
            .map(|n| 10.0 * 10f64.powf(n as f64 / 100.0))
            .collect();
        let decibels: Vec<f64> = frequencies.iter().map(|f| gain(*f)).collect();
        let (low, high) = (10_000.0, 20_000.0);
        let found = between(
            [low, at(&frequencies, &decibels, low).unwrap()],
            [high, at(&frequencies, &decibels, high).unwrap()],
        );
        assert!((found.octaves - 1.0).abs() < 1e-12, "{found:?}");
        assert!((found.across - 10_000.0).abs() < 1e-9, "{found:?}");
        assert!(
            (found.change + 20.0 * 2f64.log10()).abs() < 1e-3,
            "{found:?}"
        );
        // Two marks 2 ms apart in time are one period of 500 Hz apart.
        let timed = between([0.001, 0.2], [0.003, -0.1]);
        assert!((timed.rate - 500.0).abs() < 1e-9, "{timed:?}");
        assert!((timed.change + 0.3).abs() < 1e-12, "{timed:?}");
        assert!(timed.octaves.is_finite());
        assert!(between([0.0, 1.0], [0.0, 1.0]).rate.is_nan());
        assert!(between([-1.0, 0.0], [1.0, 0.0]).octaves.is_nan());
    }
    /// A sweep through something that squares and cubes a little of
    /// what it is given. Of a sine of 1, `x + 0.1x² + 0.05x³` makes a
    /// fundamental of 1 + 3/4 × 0.05 = 1.0375, a second harmonic of
    /// 0.1/2 = 0.05 and a third of 0.05/4 = 0.0125, at any frequency,
    /// and no fourth. The sweep stops at 15 kHz, sampled at 96 kHz, so
    /// that its third harmonic stays under half the rate. What is cut
    /// out for each harmonic is not all of its answer, and the ends of
    /// the sweep ring a little: within 2 % of each. A harmonic above
    /// where the sweep stops is not told.
    #[test]
    fn one_sweep_tells_the_gain_and_each_harmonic_against_frequency() {
        let rate = 96_000.0;
        let sweep = crate::signal::Sweep {
            start: 20.0,
            stop: 15_000.0,
            seconds: 2.0,
        };
        let input = sweep.samples(rate, 0.01);
        let output: Vec<f64> = input
            .iter()
            .map(|x| x + 0.1 * x * x + 0.05 * x * x * x)
            .collect();
        let frequencies = [100.0, 400.0, 1000.0, 3000.0, 5000.0, 9000.0];
        let found = of_sweep(&input, &output, rate, &sweep, 4, &frequencies);
        for (n, frequency) in frequencies.iter().enumerate() {
            let gain = 10f64.powf(found.gain[n] / 20.0);
            assert!((gain / 1.0375 - 1.0).abs() < 0.02, "{frequency}: {gain}");
            assert!((found.fundamental[n] / 1.0375 - 1.0).abs() < 0.02);
            let second = found.harmonics[0][n];
            let third = found.harmonics[1][n];
            let fourth = found.harmonics[2][n];
            // 15 kHz less a third of an octave is 11.9 kHz.
            if 2.0 * frequency < 11_900.0 {
                let second = second.unwrap();
                assert!(
                    (second / (0.05 / 1.0375) - 1.0).abs() < 0.02,
                    "{frequency}: second {second}"
                );
            } else {
                assert_eq!(second, None, "{frequency}");
            }
            if 3.0 * frequency < 11_900.0 {
                let third = third.unwrap();
                assert!(
                    (third / (0.0125 / 1.0375) - 1.0).abs() < 0.02,
                    "{frequency}: third {third}"
                );
                let (thd, told) = found.thd(n);
                let wanted = (0.05f64.powi(2) + 0.0125f64.powi(2)).sqrt() / 1.0375;
                if 4.0 * frequency < 11_900.0 {
                    assert_eq!(told, 3);
                    assert!(fourth.unwrap() < 2e-4, "{frequency}: fourth {fourth:?}");
                    assert!((thd / wanted - 1.0).abs() < 0.02, "{frequency}: {thd}");
                }
            } else {
                assert_eq!(third, None, "{frequency}");
            }
        }
        // The same after something that shapes the sweep on its way in,
        // as a source's own impedance does: a low-pass at about 2 kHz.
        // The gain is against what came out of the low-pass, and the
        // harmonics are of that smaller signal: with it of size p, the
        // second is 0.05 p over 1 + 0.0375 p². The low-pass is not taken
        // for distortion, though it passes the fundamental and would
        // not pass its harmonics.
        let part = 0.12;
        let mut held = 0.0;
        let shaped: Vec<f64> = input
            .iter()
            .map(|x| {
                held += part * (x - held);
                held
            })
            .collect();
        let output: Vec<f64> = shaped
            .iter()
            .map(|x| x + 0.1 * x * x + 0.05 * x * x * x)
            .collect();
        let found = of_sweep(&shaped, &output, rate, &sweep, 3, &frequencies);
        for (n, frequency) in frequencies.iter().enumerate().take(4) {
            let turn = std::f64::consts::TAU * frequency / rate;
            let p = part / (1.0 - 2.0 * (1.0 - part) * turn.cos() + (1.0 - part).powi(2)).sqrt();
            let gain = 10f64.powf(found.gain[n] / 20.0);
            let wanted = 1.0 + 0.0375 * p * p;
            assert!((gain / wanted - 1.0).abs() < 0.02, "{frequency}: {gain}");
            let second = found.harmonics[0][n].unwrap();
            let wanted = 0.05 * p / wanted;
            assert!(
                (second / wanted - 1.0).abs() < 0.03,
                "{frequency}: {second}"
            );
        }

        // Through a wire: no gain, and nothing made. The gain is read
        // over what is cut out of the answer, which is not quite all of
        // it: within 0.03 dB.
        let wire = of_sweep(&input, &input, rate, &sweep, 3, &frequencies);
        assert!(wire.gain.iter().all(|gain| gain.abs() < 0.03), "{wire:?}");
        assert!(
            wire.harmonics[0]
                .iter()
                .flatten()
                .all(|level| *level < 1e-4),
            "{wire:?}"
        );
    }
}
