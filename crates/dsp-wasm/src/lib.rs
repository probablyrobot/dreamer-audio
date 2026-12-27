//! The DSP crate as the analysis pane calls it.
//!
//! Nothing is worked out here: each function hands its arguments to
//! `daudio-dsp` (or, for writing a number, `daudio-core`) and gives back
//! what it gave, in the shapes JavaScript has: numbers, strings, and
//! arrays of numbers. So the pane and the backend report the same number
//! for the same samples.
//!
//! `tools/build-web.sh` builds it for `wasm32-unknown-unknown` and runs
//! `wasm-bindgen --target web` into `web/pkg/`, as Dreamer's `rust-wasm`
//! builder does for an app's page.

use daudio_dsp::fft::Window;
use daudio_dsp::{fft, level, response, spectrogram as grams, tone, wav};
use wasm_bindgen::prelude::*;

/// A window by its name: `none`, `hann`, `hamming`, `blackman-harris` or
/// `flat-top`. Anything else is Hann.
fn window(name: &str) -> Window {
    match name {
        "none" => Window::Rectangular,
        "hamming" => Window::Hamming,
        "blackman-harris" => Window::BlackmanHarris,
        "flat-top" => Window::FlatTop,
        _ => Window::Hann,
    }
}

/// The level of a tone of an amplitude (peak), as its root mean square in
/// `dBu` or, for anything else, dBV.
fn level_in(unit: &str, amplitude: f64) -> f64 {
    let rms = amplitude / std::f64::consts::SQRT_2;
    if unit == "dBu" {
        daudio_dsp::dbu(rms)
    } else {
        daudio_dsp::dbv(rms)
    }
}

/// The level of a tone of an amplitude (peak) in `dBu` or dBV.
#[wasm_bindgen]
pub fn level_of_tone(amplitude: f64, unit: &str) -> f64 {
    level_in(unit, amplitude)
}

/// What a signal holds at each frequency.
#[wasm_bindgen]
pub struct Spectrum(fft::Spectrum);

#[wasm_bindgen]
impl Spectrum {
    /// Hertz from one bin to the next.
    #[wasm_bindgen(getter)]
    pub fn bin(&self) -> f64 {
        self.0.bin
    }

    /// The amplitude (peak) of a tone at each bin.
    #[wasm_bindgen(getter)]
    pub fn amplitudes(&self) -> Vec<f64> {
        self.0.amplitudes.clone()
    }

    /// The frequency of each bin.
    pub fn frequencies(&self) -> Vec<f64> {
        (0..self.0.amplitudes.len())
            .map(|bin| self.0.frequency(bin))
            .collect()
    }

    /// Each bin as a level: the root mean square of a tone of its
    /// amplitude, in `dBu` or, for anything else, dBV.
    pub fn levels(&self, unit: &str) -> Vec<f64> {
        self.0
            .amplitudes
            .iter()
            .map(|amplitude| level_in(unit, *amplitude))
            .collect()
    }

    /// The largest bin's frequency and amplitude.
    pub fn peak(&self) -> Vec<f64> {
        self.0
            .peak()
            .map_or_else(Vec::new, |(at, amplitude)| vec![at, amplitude])
    }

    /// The root mean square of everything between two frequencies.
    pub fn rms_between(&self, low: f64, high: f64) -> f64 {
        self.0.rms_between(low, high)
    }

    /// The amplitude at the bin nearest a frequency.
    pub fn at(&self, frequency: f64) -> f64 {
        self.0.amplitudes[self.0.bin_of(frequency)]
    }

    /// The frequency of the bin nearest a frequency.
    pub fn bin_at(&self, frequency: f64) -> f64 {
        self.0.frequency(self.0.bin_of(frequency))
    }
}

/// The spectrum of a signal through a window. With `block` zero, of its
/// last power-of-two samples; otherwise averaged over blocks that long.
#[wasm_bindgen]
pub fn spectrum(samples: &[f64], rate: f64, window_name: &str, block: usize) -> Spectrum {
    let window = window(window_name);
    Spectrum(if block == 0 {
        fft::spectrum(samples, rate, window)
    } else {
        fft::averaged(samples, rate, block, window)
    })
}

/// A tone measured in a run.
#[wasm_bindgen]
pub struct Tone(tone::Measured);

#[wasm_bindgen]
impl Tone {
    /// How many samples at the end of the run it was measured over.
    #[wasm_bindgen(getter)]
    pub fn samples(&self) -> usize {
        self.0.samples
    }

    /// The amplitude (peak) of the fundamental.
    #[wasm_bindgen(getter)]
    pub fn fundamental(&self) -> f64 {
        self.0.harmonics.fundamental
    }

    /// The amplitudes of the second harmonic, the third, and so on.
    #[wasm_bindgen(getter)]
    pub fn harmonics(&self) -> Vec<f64> {
        self.0.harmonics.harmonics.clone()
    }

    /// The level of each harmonic against the fundamental, in decibels.
    pub fn levels(&self) -> Vec<f64> {
        (2..self.0.harmonics.harmonics.len() + 2)
            .filter_map(|order| self.0.harmonics.level(order))
            .collect()
    }

    #[wasm_bindgen(getter)]
    pub fn thd(&self) -> f64 {
        self.0.harmonics.thd()
    }

    #[wasm_bindgen(getter)]
    pub fn even(&self) -> f64 {
        self.0.harmonics.even()
    }

    #[wasm_bindgen(getter)]
    pub fn odd(&self) -> f64 {
        self.0.harmonics.odd()
    }

    #[wasm_bindgen(getter)]
    pub fn thd_and_noise(&self) -> f64 {
        self.0.thd_and_noise
    }
}

/// A tone of a known frequency measured over the whole cycles of the
/// second half of a run. Nothing for a run shorter than two cycles.
#[wasm_bindgen]
pub fn measure(samples: &[f64], rate: f64, frequency: f64, orders: usize) -> Option<Tone> {
    tone::measure(samples, rate, frequency, orders).map(Tone)
}

/// The probe a round trip is timed with, at so many samples a second.
#[wasm_bindgen]
pub fn probe(rate: f64) -> Vec<f64> {
    daudio_dsp::delay::probe(rate)
}

/// Where in what was heard the probe that was sent lies: how many
/// samples after it went out, how well the two agree there from 0 to 1,
/// how far that delay stands above the others, and 1 if that is clear
/// enough to be the probe come back. Nothing
/// where there is nothing to hold against it.
#[wasm_bindgen]
pub fn delay_of(sent: &[f64], heard: &[f64]) -> Vec<f64> {
    #[allow(clippy::cast_precision_loss)]
    daudio_dsp::delay::found(sent, heard).map_or_else(Vec::new, |found| {
        vec![
            found.samples as f64,
            found.strength,
            found.stands,
            f64::from(u8::from(found.clear())),
        ]
    })
}

/// How large a signal is: highest, lowest, mean, root mean square, root
/// mean square without the mean, peak, crest factor.
#[wasm_bindgen]
pub fn level_of(samples: &[f64]) -> Vec<f64> {
    let found = level::level(samples);
    vec![
        found.highest,
        found.lowest,
        found.mean,
        found.rms,
        found.ac_rms,
        found.peak(),
        found.crest(),
    ]
}

/// Sound read from a WAV file: its channels as one.
#[wasm_bindgen]
pub struct Sound {
    rate: u32,
    samples: Vec<f32>,
}

#[wasm_bindgen]
impl Sound {
    /// Samples a second.
    #[wasm_bindgen(getter)]
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The samples as the file has them, full scale at 1: what is played.
    #[wasm_bindgen(getter)]
    pub fn samples(&self) -> Vec<f32> {
        self.samples.clone()
    }

    /// The samples as the voltages they stand for, when a full-scale
    /// sample stands for `full_scale` volts: what is drawn and measured.
    pub fn volts(&self, full_scale: f64) -> Vec<f64> {
        self.samples
            .iter()
            .map(|&sample| f64::from(sample) * full_scale)
            .collect()
    }
}

/// A WAV file's bytes as sound; what is wrong with them otherwise.
#[wasm_bindgen]
pub fn sound(bytes: &[u8]) -> Result<Sound, String> {
    let read = wav::read(bytes)?;
    Ok(Sound {
        rate: read.rate,
        samples: read.mono(),
    })
}

/// The band within `drop` decibels of the largest gain: the peak, where
/// it is, the low corner and the high one. A corner outside the sweep is
/// not a number.
#[wasm_bindgen]
pub fn band(frequencies: &[f64], decibels: &[f64], drop: f64) -> Vec<f64> {
    response::band(frequencies, decibels, drop).map_or_else(Vec::new, |band| {
        vec![
            band.peak,
            band.peak_at,
            band.low.unwrap_or(f64::NAN),
            band.high.unwrap_or(f64::NAN),
        ]
    })
}

/// A value at a frequency between the points of a sweep.
#[wasm_bindgen]
pub fn at(frequencies: &[f64], values: &[f64], frequency: f64) -> f64 {
    response::at(frequencies, values, frequency).unwrap_or(f64::NAN)
}

/// What lies between two marks on a curve: how far apart, how much the
/// curve changed, how many octaves, and one over how far apart.
#[wasm_bindgen]
pub fn between_marks(from: f64, from_value: f64, to: f64, to_value: f64) -> Vec<f64> {
    let found = response::between([from, from_value], [to, to_value]);
    vec![found.across, found.change, found.octaves, found.rate]
}

/// A phase in degrees along a sweep as one line: the whole turns put
/// back, through the value it was given at `anchor`.
#[wasm_bindgen]
pub fn phase_as_a_line(degrees: &[f64], anchor: usize) -> Vec<f64> {
    let radians: Vec<f64> = degrees.iter().map(|degrees| degrees.to_radians()).collect();
    response::unwrapped_about(&radians, anchor)
        .into_iter()
        .map(f64::to_degrees)
        .collect()
}

/// How long each frequency takes to come through, in seconds, from a
/// phase in degrees.
#[wasm_bindgen]
pub fn group_delay(frequencies: &[f64], degrees: &[f64]) -> Vec<f64> {
    let radians: Vec<f64> = degrees.iter().map(|degrees| degrees.to_radians()).collect();
    response::group_delay(frequencies, &radians)
}

/// Spectra of one block after another.
#[wasm_bindgen]
pub struct Spectrogram(grams::Spectrogram);

#[wasm_bindgen]
impl Spectrogram {
    /// The time of the middle of the first block.
    #[wasm_bindgen(getter)]
    pub fn start(&self) -> f64 {
        self.0.start
    }

    /// The time from one block to the next.
    #[wasm_bindgen(getter)]
    pub fn step(&self) -> f64 {
        self.0.step
    }

    /// Hertz from one bin to the next.
    #[wasm_bindgen(getter)]
    pub fn bin(&self) -> f64 {
        self.0.bin
    }

    #[wasm_bindgen(getter)]
    pub fn columns(&self) -> usize {
        self.0.columns.len()
    }

    /// How many bins each column has.
    #[wasm_bindgen(getter)]
    pub fn bins(&self) -> usize {
        self.0.columns.first().map_or(0, Vec::len)
    }

    /// Every amplitude, column after column.
    pub fn amplitudes(&self) -> Vec<f64> {
        self.0.columns.concat()
    }

    /// Every bin as a level in `dBu` or dBV, column after column.
    pub fn levels(&self, unit: &str) -> Vec<f64> {
        self.0
            .columns
            .iter()
            .flatten()
            .map(|amplitude| level_in(unit, *amplitude))
            .collect()
    }

    /// The amplitude nearest a time and a frequency.
    pub fn at(&self, time: f64, frequency: f64) -> f64 {
        let Some(column) = self.0.columns.get(self.0.column_at(time)) else {
            return f64::NAN;
        };
        let bin = ((frequency / self.0.bin).round().max(0.0) as usize).min(column.len() - 1);
        column[bin]
    }
}

#[wasm_bindgen]
pub fn spectrogram(
    samples: &[f64],
    rate: f64,
    size: usize,
    hop: usize,
    window_name: &str,
) -> Spectrogram {
    Spectrogram(grams::spectrogram(
        samples,
        rate,
        size,
        hop,
        window(window_name),
    ))
}

/// A ratio of amplitudes in decibels.
#[wasm_bindgen]
pub fn decibels(ratio: f64) -> f64 {
    daudio_dsp::decibels(ratio)
}

/// A root-mean-square voltage in dBV.
#[wasm_bindgen]
pub fn dbv(rms: f64) -> f64 {
    daudio_dsp::dbv(rms)
}

/// A root-mean-square voltage in dBu.
#[wasm_bindgen]
pub fn dbu(rms: f64) -> f64 {
    daudio_dsp::dbu(rms)
}

/// A value as an engineer writes it: `4.70 mV`, `22.0 kHz`.
#[wasm_bindgen]
pub fn eng(value: f64, unit: &str) -> String {
    daudio_core::results::eng(value, unit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use daudio_dsp::signal;

    #[test]
    fn what_the_pane_is_given_is_what_the_crate_gives() {
        let rate = 48_000.0;
        let samples: Vec<f64> = signal::sine(1000.0, 0.5, rate, 9600)
            .iter()
            .zip(signal::sine(3000.0, 0.05, rate, 9600))
            .map(|(a, b)| a + b)
            .collect();
        let found = measure(&samples, rate, 1000.0, 9).unwrap();
        let native = tone::measure(&samples, rate, 1000.0, 9).unwrap();
        assert_eq!(found.fundamental(), native.harmonics.fundamental);
        assert_eq!(found.thd(), native.harmonics.thd());
        assert!((found.thd() - 0.1).abs() < 1e-9);
        assert_eq!(found.levels().len(), found.harmonics().len());
        assert!((found.levels()[1] + 20.0).abs() < 1e-6);
        assert!(measure(&samples[..10], rate, 1000.0, 9).is_none());

        let through = spectrum(&samples, rate, "flat-top", 0);
        assert_eq!(
            through.amplitudes(),
            fft::spectrum(&samples, rate, Window::FlatTop).amplitudes
        );
        assert_eq!(
            spectrum(&samples, rate, "whatever", 0).0.window,
            Window::Hann
        );
        assert_eq!(
            spectrum(&samples, rate, "hann", 1024).amplitudes().len(),
            513
        );
        assert_eq!(level_of(&samples)[6], level::level(&samples).crest());
        assert_eq!(eng(0.0047, "V"), "4.70 mV");
        // A sine of a volt peak is 0.707 V: -3.01 dBV, -0.79 dBu.
        assert!((level_of_tone(1.0, "dBV") + 3.0103).abs() < 1e-4);
        assert!((level_of_tone(1.0, "dBu") + 0.7918).abs() < 1e-3);
        let levels = through.levels("dBV");
        let bin = (1000.0 / through.bin()).round() as usize;
        assert!((levels[bin] - level_of_tone(0.5, "dBV")).abs() < 0.01);
        assert_eq!(through.frequencies()[bin], through.bin_at(1000.0));
        let gram = spectrogram(&samples, rate, 1024, 512, "hann");
        assert_eq!(gram.amplitudes().len(), gram.columns() * gram.bins());
        // The tone is a third of the way between two bins.
        let read = gram.at(0.1, 1000.0);
        assert!(read > 0.42 && read < 0.5, "{read}");
    }
}
