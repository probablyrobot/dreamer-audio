//! The sounds that come with the app: a starter set for the library.
//!
//! None is a recording. Each is made here, the same every time, by the
//! plucked-string model and the few oscillators that make the app's
//! clips, so they are ours to give away and nothing binary is in the
//! repository. They stand in for the instruments they are named for
//! until the user has recordings of their own: a string that is plucked
//! is not a guitar, and what tells a single coil from a humbucker here
//! is how bright and how loud the string is made and the source that is
//! modelled behind it, not a pickup's own voice.

use std::f64::consts::TAU;

use daudio_core::circuit::Termination;
use daudio_core::sound::Sound;
use daudio_dsp::generator::{Generator, Wave};
use daudio_dsp::signal::Noise;
use daudio_dsp::wav::Wav;

use crate::audio::{RATE, finished, music, pitch, pluck, thump, tick};

/// A sound of the starter set.
pub struct Starter {
    pub name: &'static str,
    pub instrument: &'static str,
    pub capture: &'static str,
    /// The source to model behind it: its kind, resistance, inductance
    /// and the cable's capacitance.
    pub source: Option<(
        &'static str,
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
    )>,
    pub seconds: f64,
    /// What it is and how loud.
    pub about: &'static str,
    make: fn() -> Wav,
}

const SINGLE_COIL: Option<(&str, &str, Option<&str>, Option<&str>)> =
    Some(("pickup", "6k", Some("2.5"), Some("500p")));
const HUMBUCKER: Option<(&str, &str, Option<&str>, Option<&str>)> =
    Some(("pickup", "8k", Some("4.5"), Some("500p")));
const BASS: Option<(&str, &str, Option<&str>, Option<&str>)> =
    Some(("pickup", "10k", Some("3.5"), Some("700p")));
const LINE: Option<(&str, &str, Option<&str>, Option<&str>)> = Some(("line", "100", None, None));

pub const STARTER: [Starter; 12] = [
    Starter {
        name: "guitar-single-chords",
        instrument: "guitar",
        capture: "di",
        source: SINGLE_COIL,
        seconds: 6.0,
        about: "chords strummed on a guitar with a single coil, as its pickup gives them: \
                peaks at 200 mV",
        make: || chords(0.7, 4.0, 0.2),
    },
    Starter {
        name: "guitar-single-notes",
        instrument: "guitar",
        capture: "di",
        source: SINGLE_COIL,
        seconds: 6.0,
        about: "single notes on a guitar with a single coil: peaks at 150 mV",
        make: || notes(0.6, 0.15),
    },
    Starter {
        name: "guitar-single-mutes",
        instrument: "guitar",
        capture: "di",
        source: SINGLE_COIL,
        seconds: 6.0,
        about: "palm-muted eighth notes on the low strings of a guitar with a single coil: \
                peaks at 200 mV",
        make: || mutes(0.45, 0.2),
    },
    Starter {
        name: "guitar-humbucker-chords",
        instrument: "guitar",
        capture: "di",
        source: HUMBUCKER,
        seconds: 6.0,
        about: "chords strummed on a guitar with a humbucker: darker and hotter, peaks at \
                450 mV",
        make: || chords(0.45, 4.5, 0.45),
    },
    Starter {
        name: "guitar-humbucker-notes",
        instrument: "guitar",
        capture: "di",
        source: HUMBUCKER,
        seconds: 6.0,
        about: "single notes on a guitar with a humbucker: peaks at 350 mV",
        make: || notes(0.4, 0.35),
    },
    Starter {
        name: "bass-di",
        instrument: "bass",
        capture: "di",
        source: BASS,
        seconds: 6.0,
        about: "a bass line as its pickup gives it: peaks at 300 mV",
        make: bass_line,
    },
    Starter {
        name: "piano",
        instrument: "piano",
        capture: "line",
        source: LINE,
        seconds: 8.0,
        about: "struck strings in chords with a line over them, at line level: peaks at 500 mV",
        make: piano,
    },
    Starter {
        name: "electric-piano",
        instrument: "keys",
        capture: "line",
        source: LINE,
        seconds: 8.0,
        about: "tines in chords, at line level: peaks at 500 mV",
        make: electric_piano,
    },
    Starter {
        name: "drums",
        instrument: "drums",
        capture: "line",
        source: LINE,
        seconds: 8.0,
        about: "a bass drum, a snare and a cymbal's tick in four bars, at line level: peaks at \
                700 mV",
        make: drums,
    },
    Starter {
        name: "mix",
        instrument: "mix",
        capture: "line",
        source: LINE,
        seconds: 8.0,
        about: "a few bars of music at line level, for a hi-fi amplifier: peaks at 500 mV",
        make: music,
    },
    Starter {
        name: "test-tone",
        instrument: "test",
        capture: "made",
        source: None,
        seconds: 5.0,
        about: "a sine of 1 kHz at 100 mV peak",
        make: || test(Wave::Sine { frequency: 1000.0 }, 0.1, 5.0),
    },
    Starter {
        name: "test-pink",
        instrument: "test",
        capture: "made",
        source: None,
        seconds: 5.0,
        about: "pink noise at 100 mV by root mean square",
        make: || test(Wave::Pink { seed: 1 }, 0.1, 5.0),
    },
];

impl Starter {
    /// Its record, as a sound of the library has one. It has no file:
    /// the app makes it when it is wanted.
    pub fn record(&self) -> Sound {
        Sound {
            name: self.name.to_owned(),
            instrument: self.instrument.to_owned(),
            capture: self.capture.to_owned(),
            full_scale: "1V".to_owned(),
            source: self
                .source
                .map(|(kind, resistance, inductance, capacitance)| Termination {
                    kind: kind.to_owned(),
                    resistance: Some(resistance.to_owned()),
                    inductance: inductance.map(str::to_owned),
                    capacitance: capacitance.map(str::to_owned),
                    ..Termination::default()
                }),
            seconds: self.seconds,
            rate: RATE as u32,
            channels: 1,
            from: "the app: synthesized, not a recording".to_owned(),
            licence: "made".to_owned(),
            by: String::new(),
            added: String::new(),
            hash: String::new(),
            size: 0,
            file: String::new(),
            note: self.about.to_owned(),
        }
    }

    pub fn sound(&self) -> Wav {
        (self.make)()
    }
}

/// A sound of the starter set by its name.
pub fn starter(name: &str) -> Option<&'static Starter> {
    STARTER.iter().find(|starter| starter.name == name)
}

/// Chords, the strings a little after one another: E minor, G, D, A
/// minor, C and E minor left to ring.
fn chords(bright: f64, sustain: f64, peak: f64) -> Wav {
    let mut out = vec![0.0; (6.0 * RATE) as usize];
    let mut noise = Noise::new(0x6368_6f72);
    let chords: [(f64, &[f64], f64); 6] = [
        (0.0, &[40.0, 47.0, 52.0, 55.0, 59.0, 64.0], 0.95),
        (1.0, &[43.0, 47.0, 50.0, 55.0, 59.0, 67.0], 0.95),
        (2.0, &[50.0, 57.0, 62.0, 66.0], 0.95),
        (3.0, &[45.0, 52.0, 57.0, 60.0, 64.0], 0.95),
        (4.0, &[48.0, 52.0, 55.0, 60.0, 64.0], 0.95),
        (5.0, &[40.0, 47.0, 52.0, 55.0, 59.0, 64.0], 1.0),
    ];
    for (at, notes, lasts) in chords {
        for (string, note) in notes.iter().enumerate() {
            let late = string as f64 * 0.012;
            pluck(
                &mut out,
                &mut noise,
                at + late,
                *note,
                0.6,
                bright,
                sustain,
                lasts - late,
            );
        }
    }
    finished(out, peak)
}

/// A line of single notes in E minor, up and back, then held.
fn notes(bright: f64, peak: f64) -> Wav {
    let mut out = vec![0.0; (6.0 * RATE) as usize];
    let mut noise = Noise::new(0x6e6f_7465);
    let line = [
        64.0, 67.0, 71.0, 69.0, 67.0, 64.0, 62.0, 59.0, 57.0, 59.0, 62.0, 64.0, 67.0, 69.0, 71.0,
        74.0,
    ];
    for (n, note) in line.into_iter().enumerate() {
        pluck(
            &mut out,
            &mut noise,
            n as f64 * 0.25,
            note,
            0.8,
            bright,
            2.5,
            0.5,
        );
    }
    for (at, note) in [(4.0, 76.0), (5.0, 64.0)] {
        pluck(&mut out, &mut noise, at, note, 0.8, bright, 3.0, 1.0);
    }
    finished(out, peak)
}

/// Eighth notes on the two low strings, damped by the hand: they die in
/// a tenth of a second.
fn mutes(bright: f64, peak: f64) -> Wav {
    let mut out = vec![0.0; (6.0 * RATE) as usize];
    let mut noise = Noise::new(0x6d75_7465);
    for n in 0..32 {
        let note = match (n / 8) % 4 {
            0 | 3 => 40.0,
            1 => 43.0,
            _ => 45.0,
        };
        let accent = if n % 4 == 0 { 1.0 } else { 0.7 };
        pluck(
            &mut out,
            &mut noise,
            f64::from(n) * 0.1875,
            note,
            accent,
            bright,
            0.12,
            0.17,
        );
    }
    finished(out, peak)
}

fn bass_line() -> Wav {
    crate::audio::shipped("bass").expect("the app's bass")
}

/// Adds a struck string: three strings a hair apart in pitch, hit
/// softly, ringing long.
fn strike(out: &mut [f64], noise: &mut Noise, at: f64, note: f64, loudness: f64, lasts: f64) {
    // Low strings ring longer than high ones.
    let sustain = (9.0 - (note - 36.0) * 0.12).clamp(1.5, 9.0);
    for apart in [-0.04, 0.0, 0.05] {
        pluck(
            out,
            noise,
            at,
            note + apart,
            loudness / 3.0,
            0.32,
            sustain,
            lasts,
        );
    }
}

/// Four bars of two seconds: C, A minor, F, G, a chord at the start of
/// each and a line over it.
fn piano() -> Wav {
    let mut out = vec![0.0; (8.0 * RATE) as usize];
    let mut noise = Noise::new(0x7069_616e);
    let bars: [(f64, [f64; 3], [f64; 4]); 4] = [
        (36.0, [52.0, 55.0, 60.0], [72.0, 76.0, 79.0, 76.0]),
        (33.0, [52.0, 57.0, 60.0], [72.0, 76.0, 81.0, 76.0]),
        (29.0, [53.0, 57.0, 60.0], [72.0, 77.0, 81.0, 77.0]),
        (31.0, [50.0, 55.0, 59.0], [71.0, 74.0, 79.0, 74.0]),
    ];
    for (bar, (root, chord, line)) in bars.into_iter().enumerate() {
        let at = bar as f64 * 2.0;
        strike(&mut out, &mut noise, at, root, 1.0, 2.0);
        for note in chord {
            strike(&mut out, &mut noise, at, note, 0.6, 2.0);
        }
        for (n, note) in line.into_iter().enumerate() {
            strike(&mut out, &mut noise, at + n as f64 * 0.5, note, 0.7, 0.9);
        }
    }
    finished(out, 0.5)
}

/// Adds a tine: a tone whose colour is brightest as it is struck and
/// goes to a plain sine as it dies, with a bell's ring on top that is
/// gone in a moment.
fn tine(out: &mut [f64], at: f64, note: f64, loudness: f64, lasts: f64) {
    let frequency = pitch(note);
    let start = (at * RATE) as usize;
    let count = ((lasts * RATE) as usize).min(out.len().saturating_sub(start));
    for n in 0..count {
        let time = n as f64 / RATE;
        let angle = TAU * frequency * time;
        let body = (angle + 1.1 * (-time / 0.5).exp() * angle.sin()).sin();
        let bell = 0.25 * (-time / 0.06).exp() * (angle * 7.0).sin();
        let left = ((lasts - time) / 0.03).clamp(0.0, 1.0);
        out[start + n] += (body + bell) * (-time / 1.4).exp() * left * loudness;
    }
}

/// Four bars: D minor seventh, G, C major seventh, A minor, each chord
/// struck twice.
fn electric_piano() -> Wav {
    let mut out = vec![0.0; (8.0 * RATE) as usize];
    let bars: [(f64, [f64; 4]); 4] = [
        (38.0, [53.0, 57.0, 60.0, 65.0]),
        (43.0, [53.0, 55.0, 59.0, 62.0]),
        (36.0, [52.0, 55.0, 59.0, 64.0]),
        (45.0, [52.0, 55.0, 57.0, 60.0]),
    ];
    for (bar, (root, chord)) in bars.into_iter().enumerate() {
        let at = bar as f64 * 2.0;
        tine(&mut out, at, root, 0.9, 1.9);
        for hit in [0.0, 1.25] {
            for (n, note) in chord.into_iter().enumerate() {
                tine(&mut out, at + hit + n as f64 * 0.01, note, 0.5, 1.2);
            }
        }
    }
    finished(out, 0.5)
}

/// Adds a snare: a skin's short tone under a burst of noise.
fn snare(out: &mut [f64], noise: &mut Noise, at: f64, loudness: f64) {
    let start = (at * RATE) as usize;
    let count = ((0.2 * RATE) as usize).min(out.len().saturating_sub(start));
    for n in 0..count {
        let time = n as f64 / RATE;
        let skin = (TAU * 190.0 * time).sin() * (-time / 0.04).exp();
        let wires = noise.next() * (-time / 0.06).exp();
        out[start + n] += (0.5 * skin + 0.6 * wires) * loudness;
    }
}

/// Four bars of two seconds: the bass drum on one and three, the snare
/// on two and four, the cymbal on every eighth.
fn drums() -> Wav {
    let mut out = vec![0.0; (8.0 * RATE) as usize];
    let mut noise = Noise::new(0x6472_756d);
    for bar in 0..4 {
        let at = f64::from(bar) * 2.0;
        for beat in 0..4 {
            let now = at + f64::from(beat) * 0.5;
            if beat % 2 == 0 {
                thump(&mut out, now, 1.0);
            } else {
                snare(&mut out, &mut noise, now, 0.8);
            }
            tick(&mut out, &mut noise, now, 0.15);
            tick(&mut out, &mut noise, now + 0.25, 0.1);
        }
        // A push into the next bar.
        thump(&mut out, at + 1.75, 0.6);
    }
    finished(out, 0.7)
}

/// A test signal from the generator, at its amplitude in volts with full
/// scale at 1 V.
fn test(wave: Wave, amplitude: f64, seconds: f64) -> Wav {
    let mut generator = Generator::new(wave, amplitude);
    generator.fade_in = 0.01;
    generator.fade_out = 0.01;
    let samples = generator.samples(RATE, (seconds * RATE) as usize);
    Wav {
        rate: RATE as u32,
        channels: vec![samples.into_iter().map(|sample| sample as f32).collect()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use daudio_dsp::level::level;

    /// Each is what its record says: as long, at its peak, the same every
    /// time, with nothing steady in it, and a record that passes the
    /// library's own checks.
    #[test]
    fn the_starter_sounds_are_what_their_records_say() {
        for starter in &STARTER {
            let record = starter.record();
            assert_eq!(record.problems(), Vec::<String>::new(), "{}", starter.name);
            let sound = starter.sound();
            assert_eq!(sound.rate, 48_000, "{}", starter.name);
            assert!(
                (sound.seconds() - starter.seconds).abs() < 1e-9,
                "{}: {} s",
                starter.name,
                sound.seconds()
            );
            assert_eq!(
                sound,
                starter.sound(),
                "{} is not the same twice",
                starter.name
            );
            let samples: Vec<f64> = sound.mono().iter().map(|&s| f64::from(s)).collect();
            let found = level(&samples);
            // The peak its words give, in volts with full scale at 1 V.
            let said: f64 = starter
                .about
                .split("peaks at ")
                .nth(1)
                .and_then(|rest| rest.split(" mV").next())
                .map_or(found.peak(), |millivolts| {
                    millivolts.parse::<f64>().unwrap() / 1000.0
                });
            assert!(
                (found.peak() / said - 1.0).abs() < 0.02,
                "{} peaks at {}, not {said}",
                starter.name,
                found.peak()
            );
            assert!(
                found.mean.abs() < 0.005,
                "{} rests at {}",
                starter.name,
                found.mean
            );
            assert!(found.rms > 0.005, "{} is nearly silent", starter.name);
        }
        // The names are all different, and each is found by its name.
        let mut names: Vec<&str> = STARTER.iter().map(|starter| starter.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), STARTER.len());
        assert!(starter("piano").is_some() && starter("harp").is_none());
    }

    /// The muted strings die between the notes and the ringing ones do
    /// not; the humbucker is made louder and darker than the single coil.
    #[test]
    fn the_guitars_differ_as_their_names_say() {
        let of = |name: &str| -> Vec<f64> {
            starter(name)
                .unwrap()
                .sound()
                .mono()
                .iter()
                .map(|&s| f64::from(s))
                .collect()
        };
        // Just before a muted note the one before is gone, where a chord
        // still rings: a strummed chord's first moment is many times its
        // body, so ringing is some hundredths of the peak.
        let mutes = of("guitar-single-mutes");
        let before = |samples: &[f64], at: f64| {
            let end = (at * 48_000.0) as usize;
            level(&samples[end - 480..end]).peak() / level(samples).peak()
        };
        assert!(
            before(&mutes, 0.1875 * 5.0) < 0.001,
            "{}",
            before(&mutes, 0.1875 * 5.0)
        );
        let chords = of("guitar-single-chords");
        assert!(before(&chords, 0.9) > 0.03, "{}", before(&chords, 0.9));
        // How much of a sound is above 2 kHz: the difference between
        // neighbouring samples against the samples.
        let bright = |samples: &[f64]| {
            let steps: Vec<f64> = samples.windows(2).map(|pair| pair[1] - pair[0]).collect();
            level(&steps).rms / level(samples).rms
        };
        let dark = of("guitar-humbucker-chords");
        assert!(
            bright(&dark) < bright(&chords) * 0.8,
            "{} {}",
            bright(&dark),
            bright(&chords)
        );
        assert!(level(&dark).peak() > level(&chords).peak() * 2.0);
    }
}
