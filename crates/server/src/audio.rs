//! The clips of a project, and the ones that come with the app.
//!
//! A project's clips are the WAV files in its `audio/`. The ones that
//! come with the app are not recordings: they are made here, by a
//! plucked-string model and a few oscillators, the same every time, so
//! they are ours to give away and nothing binary is kept in the
//! repository. They stand in for a guitar and a bass plugged straight
//! in, and for a piece of music at line level, until the user has their
//! own.

use std::f64::consts::TAU;
use std::path::Path;

use daudio_dsp::signal::Noise;
use daudio_dsp::wav::{self, Format, Wav};

/// Samples a second of the clips that come with the app.
const RATE: f64 = 48_000.0;

/// A clip that comes with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shipped {
    pub name: &'static str,
    /// What it is, and at what level.
    pub about: &'static str,
}

pub const SHIPPED: [Shipped; 3] = [
    Shipped {
        name: "guitar",
        about: "plucked strings as a guitar's pickup gives them, synthesized: single notes \
                then chords, 6 s, peaks at 0.25 of full scale (250 mV at the usual 1 V)",
    },
    Shipped {
        name: "bass",
        about: "a bass line as its pickup gives it, synthesized: 6 s, peaks at 0.3 of full \
                scale",
    },
    Shipped {
        name: "music",
        about: "a few bars of synthesized music at line level, for a hi-fi amplifier: 8 s, \
                peaks at 0.5 of full scale",
    },
];

/// The frequency of a note by its number, 69 being the A of 440 Hz.
fn pitch(note: f64) -> f64 {
    440.0 * 2f64.powf((note - 69.0) / 12.0)
}

/// Adds a plucked string to `out`: a burst of noise going round a delay
/// as long as one cycle, losing a little of its top each time round
/// (Karplus and Strong's string). `bright` from 0 to 1 is how hard it is
/// picked, `sustain` how many seconds it takes to fall to a thousandth.
#[allow(clippy::too_many_arguments)]
fn pluck(
    out: &mut [f64],
    noise: &mut Noise,
    at: f64,
    note: f64,
    loudness: f64,
    bright: f64,
    sustain: f64,
    lasts: f64,
) {
    let frequency = pitch(note);
    // The smoothing in the loop is itself half a sample long.
    let period = RATE / frequency - 0.5;
    let whole = period.floor() as usize;
    let part = period - whole as f64;
    // The pick's burst, smoothed for a softer pick.
    let mut line: Vec<f64> = Vec::with_capacity(whole + 1);
    let mut before = 0.0;
    for _ in 0..=whole {
        let fresh = noise.next();
        before = bright * fresh + (1.0 - bright) * before;
        line.push(before);
    }
    let mean = line.iter().sum::<f64>() / line.len() as f64;
    for sample in &mut line {
        *sample -= mean;
    }
    // Round the loop once is one cycle: a fall to a thousandth in
    // `sustain` seconds is this much a cycle.
    let keep = 0.001f64.powf(1.0 / (sustain * frequency));
    let start = (at * RATE) as usize;
    let count = ((lasts * RATE) as usize).min(out.len().saturating_sub(start));
    let size = line.len();
    let mut place = 0;
    let mut smoothed = 0.0;
    for n in 0..count {
        let first = line[place];
        let second = line[(place + 1) % size];
        // Between the sample that went in a whole loop ago and the one
        // after it, for a pitch that is not a whole number of samples;
        // then the top a string loses each time round.
        let read = first * part + second * (1.0 - part);
        smoothed = 0.5 * read + 0.5 * smoothed;
        line[place] = smoothed * keep;
        place = (place + 1) % size;
        // The hand lifts off at the end, quickly but not at once.
        let left = (count - n) as f64 / (0.02 * RATE);
        out[start + n] += read * loudness * left.min(1.0);
    }
}

/// Adds a tone with a few harmonics that swells and fades: a pad.
fn pad(out: &mut [f64], at: f64, note: f64, loudness: f64, lasts: f64) {
    let frequency = pitch(note);
    let start = (at * RATE) as usize;
    let count = ((lasts * RATE) as usize).min(out.len().saturating_sub(start));
    for n in 0..count {
        let time = n as f64 / RATE;
        let swell = (time / 0.3).min(1.0) * ((lasts - time) / 0.4).clamp(0.0, 1.0);
        let mut sample = 0.0;
        for harmonic in 1..=6 {
            let h = f64::from(harmonic);
            sample += (TAU * frequency * h * time).sin() / (h * h.sqrt());
        }
        out[start + n] += sample * swell * loudness;
    }
}

/// Adds a drum: a tone that drops in pitch as it dies.
fn thump(out: &mut [f64], at: f64, loudness: f64) {
    let start = (at * RATE) as usize;
    let count = ((0.25 * RATE) as usize).min(out.len().saturating_sub(start));
    let mut angle = 0.0;
    for n in 0..count {
        let time = n as f64 / RATE;
        angle += TAU * (45.0 + 110.0 * (-time / 0.03).exp()) / RATE;
        out[start + n] += angle.sin() * (-time / 0.08).exp() * loudness;
    }
}

/// Adds a short hiss: a cymbal's tick.
fn tick(out: &mut [f64], noise: &mut Noise, at: f64, loudness: f64) {
    let start = (at * RATE) as usize;
    let count = ((0.05 * RATE) as usize).min(out.len().saturating_sub(start));
    let mut before = 0.0;
    for n in 0..count {
        let fresh = noise.next();
        // Only the top of it: each sample less the one before.
        let top = fresh - before;
        before = fresh;
        out[start + n] += top * (-(n as f64 / RATE) / 0.012).exp() * loudness;
    }
}

/// Samples scaled so that the largest is `peak`, as sound.
fn finished(mut samples: Vec<f64>, peak: f64) -> Wav {
    let most = samples.iter().fold(0.0f64, |most, s| most.max(s.abs()));
    if most > 0.0 {
        for sample in &mut samples {
            *sample *= peak / most;
        }
    }
    Wav {
        rate: RATE as u32,
        channels: vec![samples.into_iter().map(|sample| sample as f32).collect()],
    }
}

fn guitar() -> Wav {
    let mut out = vec![0.0; (6.0 * RATE) as usize];
    let mut noise = Noise::new(0x6775_6974);
    // A line on the upper strings, in E minor.
    let line = [
        (0.0, 64.0),
        (0.25, 67.0),
        (0.5, 71.0),
        (0.75, 69.0),
        (1.0, 67.0),
        (1.25, 64.0),
        (1.5, 62.0),
        (1.75, 59.0),
    ];
    for (at, note) in line {
        pluck(&mut out, &mut noise, at, note, 0.8, 0.55, 2.5, 0.5);
    }
    // Then chords, the strings a little after one another: E minor, G,
    // D, and E minor left to ring.
    let chords: [(f64, &[f64], f64); 4] = [
        (2.0, &[40.0, 47.0, 52.0, 55.0, 59.0, 64.0], 0.95),
        (3.0, &[43.0, 47.0, 50.0, 55.0, 59.0, 67.0], 0.95),
        (4.0, &[50.0, 57.0, 62.0, 66.0], 0.95),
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
                0.7,
                4.0,
                lasts - late,
            );
        }
    }
    finished(out, 0.25)
}

fn bass() -> Wav {
    let mut out = vec![0.0; (6.0 * RATE) as usize];
    let mut noise = Noise::new(0x6261_7373);
    let line = [
        (0.0, 28.0, 0.7),
        (0.75, 28.0, 0.2),
        (1.0, 31.0, 0.45),
        (1.5, 33.0, 0.45),
        (2.0, 35.0, 0.7),
        (2.75, 33.0, 0.2),
        (3.0, 31.0, 0.45),
        (3.5, 26.0, 0.45),
        (4.0, 28.0, 0.45),
        (4.5, 40.0, 0.2),
        (4.75, 38.0, 0.2),
        (5.0, 28.0, 1.0),
    ];
    for (at, note, lasts) in line {
        pluck(&mut out, &mut noise, at, note, 1.0, 0.25, 5.0, lasts);
    }
    finished(out, 0.3)
}

fn music() -> Wav {
    let mut out = vec![0.0; (8.0 * RATE) as usize];
    let mut noise = Noise::new(0x6d75_7369);
    // Four bars of two seconds: A minor, F, C, G.
    let bars: [(f64, [f64; 3]); 4] = [
        (33.0, [57.0, 60.0, 64.0]),
        (29.0, [57.0, 60.0, 65.0]),
        (36.0, [55.0, 60.0, 64.0]),
        (31.0, [55.0, 59.0, 62.0]),
    ];
    for (bar, (root, chord)) in bars.into_iter().enumerate() {
        let at = bar as f64 * 2.0;
        for note in chord {
            pad(&mut out, at, note, 0.10, 2.0);
        }
        for beat in 0..4 {
            let now = at + f64::from(beat) * 0.5;
            pluck(&mut out, &mut noise, now, root, 0.9, 0.3, 3.0, 0.45);
            thump(&mut out, now, if beat % 2 == 0 { 0.9 } else { 0.5 });
            tick(&mut out, &mut noise, now + 0.25, 0.12);
            // The chord's notes one after another, an octave up.
            for (n, note) in chord.into_iter().enumerate() {
                let then = now + n as f64 * 0.125;
                pluck(&mut out, &mut noise, then, note + 12.0, 0.35, 0.8, 1.5, 0.4);
            }
        }
    }
    finished(out, 0.5)
}

/// A clip that comes with the app, as sound.
pub fn shipped(name: &str) -> Option<Wav> {
    match name {
        "guitar" => Some(guitar()),
        "bass" => Some(bass()),
        "music" => Some(music()),
        _ => None,
    }
}

/// A file of a project's `audio/`.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub file: String,
    /// How long it is, how many samples a second and how many channels,
    /// or why it cannot be played.
    pub sound: Result<(f64, u32, usize), String>,
}

impl Clip {
    /// `guitar.wav: 6.00 s, 48.0 kHz, 1 channel`.
    pub fn line(&self) -> String {
        match &self.sound {
            Ok((seconds, rate, channels)) => format!(
                "{}: {seconds:.2} s, {} Hz, {channels} channel{}",
                self.file,
                rate,
                if *channels == 1 { "" } else { "s" }
            ),
            Err(problem) => format!("{}: cannot be played: {problem}", self.file),
        }
    }
}

/// The WAV files in a project's `audio/`, by name.
pub fn clips(directory: &Path) -> std::io::Result<Vec<Clip>> {
    let entries = match std::fs::read_dir(directory.join("audio")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        let file = entry.file_name().to_string_lossy().into_owned();
        if !file.to_ascii_lowercase().ends_with(".wav") || !entry.file_type()?.is_file() {
            continue;
        }
        let sound = std::fs::read(entry.path())
            .map_err(|error| error.to_string())
            .and_then(|bytes| wav::read(&bytes))
            .map(|sound| (sound.seconds(), sound.rate, sound.channels.len()));
        found.push(Clip { file, sound });
    }
    found.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(found)
}

/// Puts a clip in a project's `audio/`: one that comes with the app, by
/// its name, or a WAV file from anywhere, by its path. Gives the name it
/// has there. A file of that name that is already there is left alone,
/// and that is an error unless it is the same sound.
pub fn add(directory: &Path, from: &str) -> Result<String, String> {
    let (file, bytes) = match shipped(from) {
        Some(sound) => (format!("{from}.wav"), wav::write(&sound, Format::Pcm16)),
        None => {
            let path = Path::new(from);
            let bytes = std::fs::read(path).map_err(|error| {
                let names: Vec<&str> = SHIPPED.iter().map(|clip| clip.name).collect();
                format!(
                    "`{from}` is not a clip that comes with the app ({}), and as a file it \
                     cannot be read: {error}",
                    names.join(", ")
                )
            })?;
            wav::read(&bytes).map_err(|problem| format!("`{from}`: {problem}"))?;
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .ok_or_else(|| format!("`{from}` has no file name"))?;
            (name, bytes)
        }
    };
    let audio = directory.join("audio");
    let to = audio.join(&file);
    match std::fs::read(&to) {
        Ok(there) if there == bytes => return Ok(file),
        Ok(_) => {
            return Err(format!(
                "`audio/{file}` is there already and is something else: rename one of them"
            ));
        }
        Err(_) => {}
    }
    let io = |error: std::io::Error| format!("{}: {error}", to.display());
    std::fs::create_dir_all(&audio).map_err(io)?;
    let beside = audio.join(format!(".{file}.{}.part", std::process::id()));
    std::fs::write(&beside, &bytes).map_err(io)?;
    std::fs::rename(&beside, &to).map_err(io)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use daudio_dsp::fft::{Window, spectrum};

    #[test]
    fn the_clips_that_come_with_the_app_are_the_same_every_time_and_at_their_levels() {
        for (clip, seconds, peak) in [
            ("guitar", 6.0, 0.25),
            ("bass", 6.0, 0.3),
            ("music", 8.0, 0.5),
        ] {
            let sound = shipped(clip).unwrap();
            assert_eq!(sound, shipped(clip).unwrap(), "{clip}");
            assert_eq!(sound.rate, 48_000);
            assert_eq!(sound.seconds(), seconds, "{clip}");
            let most = sound.channels[0].iter().fold(0f32, |m, s| m.max(s.abs()));
            assert!((f64::from(most) - peak).abs() < 1e-6, "{clip}: {most}");
            // Nothing at rest in it, and it ends in silence.
            let mean = sound.channels[0].iter().map(|s| f64::from(*s)).sum::<f64>()
                / sound.channels[0].len() as f64;
            assert!(mean.abs() < 2e-3, "{clip}: {mean}");
            assert!(sound.channels[0].last().unwrap().abs() < 1e-3, "{clip}");
        }
        assert!(shipped("drums").is_none());
        assert!(SHIPPED.iter().all(|clip| shipped(clip.name).is_some()));
    }

    #[test]
    fn a_plucked_string_sounds_at_the_pitch_asked_for() {
        // The A of 110 Hz, alone.
        let mut out = vec![0.0; 48_000];
        pluck(&mut out, &mut Noise::new(1), 0.0, 45.0, 1.0, 0.5, 3.0, 1.0);
        let found = spectrum(&out, RATE, Window::Hann);
        // Its strongest part is the fundamental or one of its harmonics,
        // whichever the pick's noise favoured: a whole multiple of 110 Hz
        // to within the third of a hertz the transform can place it.
        let (at, _) = found.peak().unwrap();
        let harmonic = (at / 110.0).round();
        assert!(
            harmonic >= 1.0 && (at / harmonic - 110.0).abs() < 0.3,
            "{at}"
        );
    }

    #[test]
    fn a_clip_is_added_once_and_never_written_over() {
        let project = tempfile::tempdir().unwrap();
        assert!(clips(project.path()).unwrap().is_empty());
        assert_eq!(add(project.path(), "guitar").unwrap(), "guitar.wav");
        // Again is the same sound, and nothing to do.
        assert_eq!(add(project.path(), "guitar").unwrap(), "guitar.wav");
        let found = clips(project.path()).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line(), "guitar.wav: 6.00 s, 48000 Hz, 1 channel");

        // A file from elsewhere keeps its name; one that is no sound is
        // refused, and so is one whose name is taken by another sound.
        let elsewhere = tempfile::tempdir().unwrap();
        let own = elsewhere.path().join("riff.wav");
        std::fs::write(&own, wav::write(&shipped("bass").unwrap(), Format::Pcm24)).unwrap();
        assert_eq!(
            add(project.path(), own.to_str().unwrap()).unwrap(),
            "riff.wav"
        );
        let not_sound = elsewhere.path().join("notes.wav");
        std::fs::write(&not_sound, "not sound").unwrap();
        assert!(add(project.path(), not_sound.to_str().unwrap()).is_err());
        let other = elsewhere.path().join("guitar.wav");
        std::fs::write(&other, wav::write(&shipped("bass").unwrap(), Format::Pcm16)).unwrap();
        let refused = add(project.path(), other.to_str().unwrap()).unwrap_err();
        assert!(refused.contains("is there already"), "{refused}");
        let missing = add(project.path(), "drums").unwrap_err();
        assert!(missing.contains("guitar, bass, music"), "{missing}");
        assert_eq!(clips(project.path()).unwrap().len(), 2);
    }
}
