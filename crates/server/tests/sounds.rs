//! The sound library: what is taken into it and what is refused, where
//! its files go, and that a sound of it plays through a circuit with the
//! level and the source its record gives.

mod common;

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use common::Bench;
use daudio_core::ProjectPath;
use daudio_core::analysis::Analysis;
use daudio_core::circuit::Circuit;
use daudio_dsp::wav::{self, Format, Wav};
use daudio_server::db::Database;
use daudio_server::projects::Repository;
use daudio_server::sim::analyses::run_on;
use daudio_server::sim::{Ngspice, Runner};
use daudio_server::sounds::{self, New, SoundError};
use serde_json::json;
use tempfile::TempDir;

const TODAY: &str = "2027-01-31";

/// A projects repository with its database, and somewhere to make files
/// to add.
struct Shelf {
    bench: Bench,
    files: TempDir,
    database: Database,
}

impl Shelf {
    fn new() -> Self {
        let bench = Bench::empty();
        let database = Database::open(&bench.store().repository().database()).unwrap();
        Self {
            bench,
            files: TempDir::new().unwrap(),
            database,
        }
    }

    fn repository(&self) -> Repository {
        Repository::open(self.bench.projects.path())
            .unwrap()
            .unwrap()
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let file = self.files.path().join(name);
        std::fs::write(&file, bytes).unwrap();
        file
    }

    fn add(&mut self, new: &New) -> Result<sounds::Added, SoundError> {
        let repository = self.repository();
        sounds::add(&mut self.database, &repository, new, TODAY)
    }

    fn library(&self) -> sounds::Library {
        sounds::library(&self.database, &self.repository()).unwrap()
    }
}

/// A second of a decaying note, as 16-bit WAV.
fn note(frequency: f32, peak: f32) -> Vec<u8> {
    wav::write(
        &Wav {
            rate: 48_000,
            channels: vec![samples(frequency, peak)],
        },
        Format::Pcm16,
    )
}

fn samples(frequency: f32, peak: f32) -> Vec<f32> {
    (0..48_000)
        .map(|n| {
            let t = n as f32 / 48_000.0;
            peak * (TAU * frequency * t).sin() * (-3.0 * t).exp()
        })
        .collect()
}

fn guitar(file: PathBuf) -> New {
    New {
        file,
        name: Some("my-strat".to_owned()),
        instrument: "guitar".to_owned(),
        capture: "di".to_owned(),
        full_scale: Some("400mV".to_owned()),
        licence: "own".to_owned(),
        ..New::default()
    }
}

fn piano(file: PathBuf) -> New {
    New {
        file,
        instrument: "piano".to_owned(),
        capture: "line".to_owned(),
        full_scale: Some("1.5V".to_owned()),
        licence: "CC-BY-4.0".to_owned(),
        by: "A Player".to_owned(),
        ..New::default()
    }
}

/// A FLAC file of one channel of 16-bit samples, written the plainest
/// way the format has: every sample as it is.
fn flac(rate: u32, samples: &[i16]) -> Vec<u8> {
    fn crc8(bytes: &[u8]) -> u8 {
        bytes.iter().fold(0, |mut crc, byte| {
            crc ^= byte;
            for _ in 0..8 {
                crc = if crc & 0x80 != 0 {
                    (crc << 1) ^ 0x07
                } else {
                    crc << 1
                };
            }
            crc
        })
    }
    fn crc16(bytes: &[u8]) -> u16 {
        bytes.iter().fold(0, |mut crc, byte| {
            crc ^= u16::from(*byte) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 {
                    (crc << 1) ^ 0x8005
                } else {
                    crc << 1
                };
            }
            crc
        })
    }
    const BLOCK: usize = 4096;
    let mut out = b"fLaC".to_vec();
    // The one metadata block, and the last: what the stream is.
    out.extend([0x80, 0, 0, 34]);
    out.extend((BLOCK as u16).to_be_bytes());
    out.extend((BLOCK as u16).to_be_bytes());
    out.extend([0; 6]);
    let total = samples.len() as u64;
    // 20 bits of rate, 3 of channels less one, 5 of bits less one, 36 of
    // how many samples.
    let packed: u64 = (u64::from(rate) << 44) | (15 << 36) | total;
    out.extend(packed.to_be_bytes());
    out.extend([0; 16]);
    for (number, block) in samples.chunks(BLOCK).enumerate() {
        assert!(number < 128, "a frame number of one byte");
        // Sync, fixed block size; block size and rate from 16-bit and
        // the stream's; one channel, 16 bits.
        let mut frame = vec![0xff, 0xf8, 0x70, 0x08, number as u8];
        frame.extend((block.len() as u16 - 1).to_be_bytes());
        frame.push(crc8(&frame));
        // A verbatim subframe.
        frame.push(0x02);
        for sample in block {
            frame.extend(sample.to_be_bytes());
        }
        frame.extend(crc16(&frame).to_be_bytes());
        out.extend(frame);
    }
    out
}

#[test]
fn a_guitar_and_a_piano_are_added_with_what_they_are() {
    let mut shelf = Shelf::new();
    let added = shelf
        .add(&guitar(shelf.file("take 3.wav", &note(110.0, 0.5))))
        .unwrap();
    // A guitar straight in is a pickup, unless something else is said.
    let source = added.sound.source.as_ref().unwrap();
    assert_eq!(source.kind, "pickup");
    assert_eq!(
        (source.resistance.as_deref(), source.inductance.as_deref()),
        (Some("6k"), Some("2.5"))
    );
    assert!(
        added.notes[0].contains("a pickup with the usual values"),
        "{:?}",
        added.notes
    );
    assert_eq!(added.sound.full_scale, "400mV");
    assert_eq!(added.sound.from, "take 3.wav");
    assert_eq!(added.sound.added, TODAY);
    assert_eq!(added.sound.file, "my-strat.wav");
    assert_eq!(added.sound.hash.len(), 64);
    assert!((added.sound.seconds - 1.0).abs() < 1e-6);

    let added = shelf
        .add(&piano(shelf.file("Upright Piano.wav", &note(220.0, 0.8))))
        .unwrap();
    assert_eq!(added.sound.name, "upright-piano");
    assert_eq!(added.sound.source.as_ref().unwrap().kind, "line");
    assert_eq!(added.sound.by, "A Player");

    let library = shelf.library();
    assert!(
        shelf
            .bench
            .projects
            .path()
            .join("sounds/my-strat.wav")
            .is_file()
    );
    assert!(
        shelf
            .bench
            .projects
            .path()
            .join("sounds/upright-piano.wav")
            .is_file()
    );
    // The ones that were added come first, then what comes with the app.
    let names: Vec<&str> = library
        .sounds
        .iter()
        .map(|sound| sound.name.as_str())
        .collect();
    assert_eq!(&names[..2], ["my-strat", "upright-piano"]);
    assert!(names.contains(&"guitar-single-chords"), "{names:?}");
    let found: Vec<&str> = library
        .search("player", None)
        .iter()
        .map(|sound| sound.name.as_str())
        .collect();
    assert_eq!(found, ["upright-piano"]);
    assert!(
        library
            .search("", Some("piano"))
            .iter()
            .all(|sound| sound.instrument == "piano")
    );
    // What a line of the list says: the level and the source with it.
    let line = library.line(library.find("my-strat").unwrap());
    assert!(line.starts_with("my-strat  guitar, di"), "{line}");
    assert!(
        line.contains("400mV") && line.contains("pickup") && line.contains("own"),
        "{line}"
    );

    // Its samples are the file's, and its picture is in volts.
    let picture = sounds::picture(&library, "my-strat", 100).unwrap();
    assert!((picture.peak - 0.2).abs() < 0.005, "{}", picture.peak);
    assert_eq!(picture.time.len(), 100);

    // Read again without the backend: the same records.
    let again = sounds::library_of(&shelf.repository()).unwrap();
    assert_eq!(again.sounds, library.sounds);
}

#[test]
fn a_flac_file_is_taken_and_is_the_same_samples() {
    let mut shelf = Shelf::new();
    let wanted = samples(196.0, 0.5);
    let whole: Vec<i16> = wanted
        .iter()
        .map(|sample| (sample * 32768.0).round() as i16)
        .collect();
    let new = New {
        name: Some("bass-take".to_owned()),
        instrument: "bass".to_owned(),
        ..guitar(shelf.file("bass.flac", &flac(48_000, &whole)))
    };
    let added = shelf.add(&new).unwrap();
    assert_eq!(added.sound.file, "bass-take.flac");
    assert_eq!((added.sound.rate, added.sound.channels), (48_000, 1));
    let library = shelf.library();
    let audio = library.audio(library.find("bass-take").unwrap()).unwrap();
    assert_eq!(audio.channels[0].len(), wanted.len());
    for (got, wanted) in audio.channels[0].iter().zip(&whole) {
        assert!((got - f32::from(*wanted) / 32768.0).abs() < 1e-6);
    }
    // A FLAC file that is cut short is not one.
    let cut = &flac(48_000, &whole)[..5000];
    let refused = shelf
        .add(&New {
            name: Some("cut".to_owned()),
            ..guitar(shelf.file("cut.flac", cut))
        })
        .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("not a FLAC file that can be read"),
        "{refused}"
    );
}

#[test]
fn what_cannot_be_kept_is_refused_and_nothing_of_it_stays() {
    let mut shelf = Shelf::new();
    let file = shelf.file("riff.wav", &note(110.0, 0.5));
    let refused = |shelf: &mut Shelf, new: New| -> String {
        let error = shelf.add(&new).unwrap_err();
        assert!(matches!(error, SoundError::Refused(_)), "{error:?}");
        error.to_string()
    };
    for (licence, said) in [
        ("", "its licence is not known"),
        ("unknown", "its licence is not known"),
        ("all rights reserved", "does not allow keeping a copy"),
        ("GPL-3.0", "is not a licence this knows"),
    ] {
        let text = refused(
            &mut shelf,
            New {
                licence: licence.to_owned(),
                ..guitar(file.clone())
            },
        );
        assert!(text.starts_with("this sound is not kept: "), "{text}");
        assert!(text.contains(said), "{licence}: {text}");
    }
    // A licence that wants its maker named, without one.
    let text = refused(
        &mut shelf,
        New {
            by: String::new(),
            ..piano(file.clone())
        },
    );
    assert!(text.contains("CC-BY-4.0") && text.contains("by"), "{text}");
    // What is not a sound, whatever it is called.
    let made = shelf.file("notes.wav", b"these are words, not sound");
    let text = refused(&mut shelf, guitar(made));
    assert!(text.contains("neither a WAV nor a FLAC file"), "{text}");
    let made = shelf.file("empty.wav", b"");
    let text = refused(&mut shelf, guitar(made));
    assert!(text.contains("neither a WAV nor a FLAC file"), "{text}");
    // A name that is more than a name, or the app's own.
    for (name, said) in [
        ("../outside", "small letters"),
        ("My Strat", "small letters"),
        ("guitar-single-chords", "comes with the app"),
    ] {
        let text = refused(
            &mut shelf,
            New {
                name: Some(name.to_owned()),
                ..guitar(file.clone())
            },
        );
        assert!(text.contains(said), "{name}: {text}");
    }
    for (new, said) in [
        (
            New {
                instrument: "kazoo".to_owned(),
                ..guitar(file.clone())
            },
            "kazoo",
        ),
        (
            New {
                capture: "phone".to_owned(),
                ..guitar(file.clone())
            },
            "phone",
        ),
        (
            New {
                full_scale: Some("loud".to_owned()),
                ..guitar(file.clone())
            },
            "loud",
        ),
        (
            New {
                full_scale: Some("0V".to_owned()),
                ..guitar(file.clone())
            },
            "0V",
        ),
    ] {
        let text = refused(&mut shelf, new);
        assert!(text.contains(said), "{text}");
    }
    // After all that the library is the starter set and nothing more,
    // and no file was written.
    assert!(
        shelf
            .library()
            .sounds
            .iter()
            .all(|sound| sound.file.is_empty())
    );
    let kept = shelf.bench.projects.path().join("sounds");
    assert!(!kept.exists() || std::fs::read_dir(&kept).unwrap().next().is_none());

    // The same name twice.
    shelf.add(&guitar(file.clone())).unwrap();
    let text = refused(&mut shelf, guitar(file));
    assert!(
        text.contains("is in the library already, and is this same file"),
        "{text}"
    );
    let made = shelf.file("other.wav", &note(82.0, 0.5));
    let text = refused(&mut shelf, guitar(made));
    assert!(text.contains("it is another file"), "{text}");
}

#[test]
fn a_removed_sound_goes_to_the_trash_and_a_lost_file_comes_back_only_as_itself() {
    let mut shelf = Shelf::new();
    let bytes = note(110.0, 0.5);
    let original = shelf.file("riff.wav", &bytes);
    shelf.add(&guitar(original.clone())).unwrap();
    let kept = shelf.bench.projects.path().join("sounds/my-strat.wav");

    // The file is lost: the record stays and says so.
    std::fs::remove_file(&kept).unwrap();
    let library = shelf.library();
    let sound = library.find("my-strat").unwrap();
    assert!(!library.present(sound));
    assert!(
        library.line(sound).contains("its file is not here"),
        "{}",
        library.line(sound)
    );
    let missing = library.audio(sound).unwrap_err();
    assert!(matches!(missing, SoundError::Missing(_)), "{missing:?}");
    assert!(
        missing.to_string().contains("daudio sounds get my-strat"),
        "{missing}"
    );

    // Another file is not it, however alike.
    let other = shelf.file("other.wav", &note(110.0, 0.4));
    let refused = sounds::restore(&library, "my-strat", &other).unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("is not the file its record was made from"),
        "{refused}"
    );
    assert!(!kept.exists());
    sounds::restore(&library, "my-strat", &original).unwrap();
    assert_eq!(std::fs::read(&kept).unwrap(), bytes);
    let refused = sounds::restore(&library, "my-strat", &original).unwrap_err();
    assert!(refused.to_string().contains("is here already"), "{refused}");

    // Removed: nothing is unlinked.
    let repository = shelf.repository();
    let removed = sounds::remove(&mut shelf.database, &repository, "my-strat").unwrap();
    assert_eq!(removed.name, "my-strat");
    assert!(!kept.exists());
    let trash = shelf.bench.projects.path().join(".trash/sounds");
    let mut trashed: Vec<String> = std::fs::read_dir(&trash)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    trashed.sort();
    assert_eq!(trashed.len(), 2, "{trashed:?}");
    assert!(
        trashed[0].ends_with(".json") && trashed[1].ends_with(".wav"),
        "{trashed:?}"
    );
    assert!(shelf.library().find("my-strat").is_err());
    // What comes with the app is not there to remove.
    let refused = sounds::remove(&mut shelf.database, &repository, "piano").unwrap_err();
    assert!(
        refused.to_string().contains("comes with the app"),
        "{refused}"
    );
    let gone = sounds::remove(&mut shelf.database, &repository, "my-strat").unwrap_err();
    assert!(matches!(gone, SoundError::NotFound(_)), "{gone:?}");
}

#[test]
fn a_sound_is_copied_into_a_project_as_a_clip() {
    let mut shelf = Shelf::new();
    shelf
        .add(&guitar(shelf.file("riff.wav", &note(110.0, 0.5))))
        .unwrap();
    let project = shelf.files.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let library = shelf.library();
    for name in ["my-strat", "electric-piano"] {
        let file = sounds::copy(&library, name, &project).unwrap();
        assert_eq!(file, format!("{name}.wav"));
        let clip = wav::read(&std::fs::read(project.join("audio").join(&file)).unwrap()).unwrap();
        assert_eq!(clip.channels.len(), 1);
    }
}

#[test]
fn a_sound_is_called_something_else_and_played_as_it_is() {
    use daudio_server::playback;
    let mut shelf = Shelf::new();
    shelf
        .add(&guitar(shelf.file("riff.wav", &note(110.0, 0.5))))
        .unwrap();
    let repository = shelf.repository();
    let before = shelf.library().find("my-strat").unwrap().clone();
    let sounds_dir = shelf.bench.projects.path().join("sounds");

    // Its record's name and its file's change, and nothing else of it.
    let renamed =
        sounds::rename(&mut shelf.database, &repository, "my-strat", "strat-riff").unwrap();
    assert_eq!(renamed.file, "strat-riff.wav");
    assert!(sounds_dir.join("strat-riff.wav").is_file());
    assert!(!sounds_dir.join("my-strat.wav").exists());
    let mut expected = before.clone();
    expected.name = "strat-riff".to_owned();
    expected.file = "strat-riff.wav".to_owned();
    assert_eq!(shelf.library().find("strat-riff").unwrap(), &expected);
    assert!(shelf.library().find("my-strat").is_err());

    // What is refused: a name that is none, one that is taken, and a
    // sound that comes with the app.
    for (name, to, why) in [
        ("strat-riff", "Strat Riff", "small letters"),
        ("strat-riff", "piano", "already"),
        ("piano", "grand", "comes with the app"),
    ] {
        let refused = sounds::rename(&mut shelf.database, &repository, name, to).unwrap_err();
        assert!(refused.to_string().contains(why), "{refused}");
    }
    assert!(sounds_dir.join("strat-riff.wav").is_file());

    // Heard as it is, by `sound:NAME`: its own samples and levels, at
    // the full scale its record says. A clip of a project by its file.
    let library = shelf.library();
    let project = shelf.files.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let cache = shelf.files.path().join("cache");
    let heard = playback::other("sound:strat-riff", &library, &project, &cache)
        .unwrap()
        .unwrap();
    assert_eq!(heard.sound.id, "sound:strat-riff");
    assert_eq!(heard.sound.rate, 48_000);
    assert!((heard.sound.peak - 0.5).abs() < 0.01, "{:?}", heard.sound);
    let read = wav::read(&std::fs::read(&heard.file).unwrap()).unwrap();
    assert_eq!(read.channels.len(), 1);
    assert_eq!(read.mono(), library.audio(&expected).unwrap().mono());
    // One that comes with the app is made, and heard the same way.
    let made = playback::other("sound:test-tone", &library, &project, &cache)
        .unwrap()
        .unwrap();
    assert!(made.sound.seconds > 4.9, "{:?}", made.sound);
    sounds::copy(&library, "strat-riff", &project).unwrap();
    let clip = playback::other("clip:strat-riff.wav", &library, &project, &cache)
        .unwrap()
        .unwrap();
    assert_eq!(clip.sound.id, "clip:strat-riff.wav");
    assert_eq!(clip.file, project.join("audio/strat-riff.wav"));
    // What is not there says so, a path is not a clip's name, and
    // another form of id is no business of this.
    for (id, why) in [
        ("sound:nothing", "there is no sound `nothing`"),
        ("clip:absent.wav", "there is no clip `absent.wav`"),
        ("clip:../circuit.json", "is not the name of a clip"),
    ] {
        let refused = playback::other(id, &library, &project, &cache)
            .unwrap()
            .unwrap_err();
        assert!(refused.contains(why), "{refused}");
    }
    assert!(playback::other("7:out", &library, &project, &cache).is_none());
}

fn fixture(name: &str) -> Circuit {
    let path = format!(
        "{}/../../fixtures/circuits/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    Circuit::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Whether there is an ngspice: without one the test is skipped with a
/// note, unless the tests that make a simulation are required.
fn ngspice() -> bool {
    if Ngspice::find().is_ok() {
        return true;
    }
    assert!(
        std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
        "DAUDIO_SIM_TESTS=required, and there is no ngspice"
    );
    eprintln!("skipped: there is no ngspice");
    false
}

#[tokio::test]
async fn each_kind_of_sound_is_rendered_through_the_overdrive() {
    if !ngspice() {
        return;
    }
    let mut shelf = Shelf::new();
    shelf
        .add(&guitar(shelf.file("riff.wav", &note(110.0, 0.5))))
        .unwrap();
    shelf
        .add(&piano(shelf.file("upright-piano.wav", &note(220.0, 0.8))))
        .unwrap();
    let library = shelf.library();
    let directory = TempDir::new().unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    let models = daudio_core::models::Library::generic();
    let run = async |settings: serde_json::Value| {
        let analysis: Analysis = serde_json::from_value(settings).unwrap();
        run_on(
            &runner,
            models,
            &library,
            fixture("overdrive"),
            Path::new(directory.path()),
            &ProjectPath::root(),
            &analysis,
        )
        .await
    };
    let input_peak = |report: &daudio_server::sim::Report| -> f64 {
        let table = report
            .table("waveforms")
            .unwrap_or_else(|| panic!("{report:?}"));
        let column = table
            .columns
            .iter()
            .find(|column| column.name.contains("in"))
            .unwrap();
        column
            .values
            .iter()
            .fold(0.0_f64, |peak, value| peak.max(value.abs()))
    };

    // The guitar: full scale is 400 mV, so a peak of half of it is
    // 200 mV at the source; behind a pickup's impedance and into the
    // pedal's input a little less arrives.
    let guitar = run(json!({ "name": "g", "kind": "tran", "time": "0.2s",
        "signal": { "kind": "sound", "name": "my-strat" } }))
    .await
    .unwrap();
    let arrived = input_peak(&guitar);
    assert!((0.12..=0.2).contains(&arrived), "{arrived}");
    // Told another full scale, the same file is another voltage.
    let louder = run(json!({ "name": "g", "kind": "tran", "time": "0.2s",
        "signal": { "kind": "sound", "name": "my-strat", "full_scale": "800mV" } }))
    .await
    .unwrap();
    let ratio = input_peak(&louder) / arrived;
    assert!((ratio - 2.0).abs() < 0.05, "{ratio}");

    // Each rendered: the files are there and say what was played.
    for name in [
        "my-strat",
        "upright-piano",
        "guitar-humbucker-chords",
        "electric-piano",
    ] {
        let report = run(json!({ "name": name, "kind": "render", "time": "0.3s",
            "signal": { "kind": "sound", "name": name } }))
        .await
        .unwrap_or_else(|error| panic!("{name}: {error}"));
        let text = report.summary.join("\n");
        assert!(text.contains(&format!("the sound `{name}`")), "{text}");
        assert!(!report.audio.is_empty(), "{name}: no sound was rendered");
    }

    // A sound there is none of, and one whose file is not here.
    let none = run(json!({ "name": "x", "kind": "render",
        "signal": { "kind": "sound", "name": "theremin" } }))
    .await
    .unwrap_err();
    assert!(
        none.to_string().contains("there is no sound `theremin`"),
        "{none}"
    );
    std::fs::remove_file(shelf.bench.projects.path().join("sounds/my-strat.wav")).unwrap();
    let lost = run(json!({ "name": "x", "kind": "render",
        "signal": { "kind": "sound", "name": "my-strat" } }))
    .await
    .unwrap_err();
    assert!(
        lost.to_string().contains("daudio sounds get my-strat"),
        "{lost}"
    );
}

/// A render brings its sound to the simulation's rate before ngspice is
/// run, which takes seconds for a sound of eight: until then there is no
/// run of ngspice to stop. A cancel stops it all the same, and is
/// answered while the render works, on a backend that answers from this
/// one thread as much as on one with many.
#[tokio::test]
async fn a_render_still_working_on_its_sound_is_stopped_by_a_cancel() {
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(
            &ProjectPath::root(),
            "booster",
            &daudio_server::projects::Start::Empty,
        )
        .unwrap();
    let circuit = format!(
        "{}/../../fixtures/circuits/booster.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::copy(circuit, store.directory(&made).join("circuit.json")).unwrap();
    let server = bench.start().await;
    let info = server.info().clone();
    let mut events = common::connect(&server).await;

    let run = {
        let info = info.clone();
        tokio::spawn(async move {
            daudio_server::client::post_within(
                &info,
                "/api/sim/run",
                &json!({
                    "project": "booster",
                    "settings": {
                        "name": "sound-render",
                        "kind": "render",
                        "signal": { "kind": "sound", "name": "piano" },
                    },
                }),
                std::time::Duration::from_secs(600),
            )
            .await
        })
    };
    // Asked until it finds the render.
    let cancel = async || {
        daudio_server::client::post(&info, "/api/sim/cancel", &json!({ "project": "booster" }))
            .await
            .unwrap()
    };
    loop {
        assert!(!run.is_finished(), "{:?}", run.await);
        if cancel().await["cancelled"] == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let ended = run.await.unwrap().unwrap_err().to_string();
    assert!(ended.contains("the run was cancelled"), "{ended}");
    // Nothing of it is left to stop.
    assert_eq!(cancel().await["cancelled"], 0);
    // And it was the render's own work that was stopped: ngspice was
    // never run for it. A backend that the work keeps from answering
    // hears of the cancel only once ngspice runs, and stops that.
    daudio_server::client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "booster" }),
    )
    .await
    .unwrap();
    loop {
        match common::next_event(&mut events).await {
            daudio_core::Event::ProjectSelected { .. } => break,
            event => assert!(
                !matches!(
                    event,
                    daudio_core::Event::RunStarted { .. } | daudio_core::Event::RunFinished { .. }
                ),
                "{event:?}"
            ),
        }
    }
    server.shutdown().await.unwrap();
}
