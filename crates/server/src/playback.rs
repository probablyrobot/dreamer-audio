//! What there is to hear and what is asked to be played.
//!
//! The backend makes no sound. It holds what is wanted, in memory only,
//! gives the analysis pane the files, and keeps what the pane says back,
//! so that a command or an agent can start and stop playing and learn
//! what is played without being able to hear it.

use std::path::PathBuf;

use daudio_core::ProjectPath;
use daudio_core::playback::{
    Asked, Heard, PlayOp, Playback, Side, Sound, SoundId, Which, matched_gains, region_problem,
};
use daudio_dsp::{level, wav};

use crate::sim::Kept;

/// A sound with where its file is, in the cache.
#[derive(Debug, Clone)]
pub struct Listed {
    pub sound: Sound,
    pub file: PathBuf,
}

/// Every sound of the kept renders, the newest render first. `now` is
/// the hash of the circuit's netlist as it is.
pub fn sounds(kept: &[Kept], now: Option<&str>) -> Vec<Listed> {
    let mut listed = Vec::new();
    for kept in kept.iter().rev() {
        let stale = kept.stamp.is_none() || kept.stamp.as_deref() != now;
        for (setting, rendered) in kept.report.audio.iter().enumerate() {
            let with = rendered
                .at
                .as_ref()
                .map(|at| format!(", {at}"))
                .unwrap_or_default();
            let mut one = |which: Which, file: &str, what: String, full_scale: f64| {
                let id = SoundId {
                    run: kept.id,
                    setting,
                    which,
                };
                // A file that has gone from the cache is not offered.
                let Ok(bytes) = std::fs::read(file) else {
                    return;
                };
                let Ok(read) = wav::read(&bytes) else { return };
                let samples: Vec<f64> = read.mono().iter().map(|&s| f64::from(s)).collect();
                let found = level::level(&samples);
                listed.push(Listed {
                    sound: Sound {
                        id: id.to_string(),
                        name: kept.report.name.clone(),
                        what,
                        of: rendered.clip.clone(),
                        made: kept.at,
                        stale,
                        rate: rendered.rate,
                        seconds: rendered.seconds,
                        full_scale,
                        peak: found.peak(),
                        rms: found.rms,
                    },
                    file: PathBuf::from(file),
                });
            };
            let out = match &rendered.cabinet {
                Some(cabinet) => format!("out through the cabinet `{cabinet}`{with}"),
                None => format!("out{with}"),
            };
            one(
                Which::Output,
                &rendered.output,
                out,
                rendered.output_full_scale,
            );
            if let Some(dry) = &rendered.dry {
                one(
                    Which::Dry,
                    dry,
                    format!("out before the cabinet{with}"),
                    rendered.output_full_scale,
                );
            }
            one(
                Which::Input,
                &rendered.input,
                format!("in{with}"),
                rendered.full_scale,
            );
        }
    }
    listed
}

/// How a sound of the library is named to be played as it is, and a
/// clip of the project's `audio/`: `sound:guitar-riff`, `clip:take.wav`.
pub const OF_LIBRARY: &str = "sound:";
pub const OF_PROJECT: &str = "clip:";

/// A sound that is no render's, to hear as it is before anything is
/// run: one of the library by `sound:NAME`, or a clip of the project by
/// `clip:FILE`. None for an id of another form. A library sound is
/// written once into the cache as the WAV a pane reads, whatever form
/// its file has.
pub fn other(
    id: &str,
    library: &crate::sounds::Library,
    project: &std::path::Path,
    cache: &std::path::Path,
) -> Option<Result<Listed, String>> {
    let heard =
        |id: &str, name: &str, what: &str, full_scale: f64, wav: &wav::Wav, file: PathBuf| {
            let samples: Vec<f64> = wav.mono().iter().map(|&s| f64::from(s)).collect();
            let found = level::level(&samples);
            Listed {
                sound: Sound {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    what: what.to_owned(),
                    of: name.to_owned(),
                    made: 0,
                    stale: false,
                    rate: wav.rate,
                    seconds: wav.seconds(),
                    full_scale,
                    peak: found.peak(),
                    rms: found.rms,
                },
                file,
            }
        };
    if let Some(name) = id.strip_prefix(OF_LIBRARY) {
        return Some((|| {
            let record = library.find(name).map_err(|error| error.to_string())?;
            let audio = library.audio(record).map_err(|error| error.to_string())?;
            let full_scale = daudio_core::circuit::parse_quantity(
                &record.full_scale,
                daudio_core::circuit::Unit::Volt,
            )
            .unwrap_or(1.0);
            let directory = cache.join("play");
            std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
            let mark = if record.hash.is_empty() {
                "made"
            } else {
                &record.hash[..record.hash.len().min(16)]
            };
            let file = directory.join(format!("{name}-{mark}.wav"));
            let mono = wav::Wav {
                rate: audio.rate,
                channels: vec![audio.mono()],
            };
            if !file.is_file() {
                let part = file.with_extension("part");
                std::fs::write(&part, wav::write(&mono, wav::Format::Float32))
                    .and_then(|()| std::fs::rename(&part, &file))
                    .map_err(|error| error.to_string())?;
            }
            Ok(heard(
                id,
                name,
                "the sound as it is, through nothing",
                full_scale,
                &mono,
                file,
            ))
        })());
    }
    if let Some(name) = id.strip_prefix(OF_PROJECT) {
        return Some((|| {
            if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
                return Err(format!("`{name}` is not the name of a clip"));
            }
            let file = project.join("audio").join(name);
            let bytes = std::fs::read(&file).map_err(|_| {
                format!("there is no clip `{name}` in the project's audio/; `daudio audio list` names them")
            })?;
            let audio = wav::read(&bytes)?;
            Ok(heard(
                id,
                name,
                "the clip as it is, through nothing",
                1.0,
                &audio,
                file,
            ))
        })());
    }
    None
}

fn found<'a>(listed: &'a [Listed], id: &str) -> Result<&'a Listed, String> {
    if let Some(one) = listed.iter().find(|one| one.sound.id == id) {
        return Ok(one);
    }
    let wanted: SoundId = id.parse()?;
    let wanted = wanted.to_string();
    listed
        .iter()
        .find(|one| one.sound.id == wanted)
        .ok_or_else(|| {
            format!(
                "there is no sound `{wanted}`: the sounds there are come from the renders \
                 whose reports are kept, and `daudio play list` names them"
            )
        })
}

fn gains(playback: &Playback) -> (f64, f64) {
    match (&playback.b, playback.matched) {
        (Some(b), true) => matched_gains(playback.a.rms, b.rms),
        _ => (1.0, 1.0),
    }
}

/// What is played after `op`, from what was (`was`) and the sounds there
/// are. Nothing is changed when the answer is a refusal. What another
/// project played is not gone on from, but the counts go on from it, so
/// that a pane never takes a new asking for one it has acted on.
pub fn changed(
    project: &ProjectPath,
    was: Option<&Playback>,
    listed: &[Listed],
    op: &PlayOp,
) -> Result<Playback, String> {
    let nothing = || "nothing has been asked to play: start with `daudio play start`".to_owned();
    let before = was;
    let was = was.filter(|was| &was.project == project);
    let mut next = match op {
        PlayOp::Start(asked) => started(
            project,
            was,
            before.map_or(0, |before| before.started),
            listed,
            asked,
        )?,
        PlayOp::Stop => {
            let mut next = was.cloned().ok_or_else(nothing)?;
            next.playing = false;
            next
        }
        PlayOp::Hear { side } => {
            let mut next = was.cloned().ok_or_else(nothing)?;
            if *side == Side::B && next.b.is_none() {
                return Err(
                    "there is no B to switch to: start with a second sound (`--against`)"
                        .to_owned(),
                );
            }
            next.hear = *side;
            next
        }
        PlayOp::Loop { region } => {
            let mut next = was.cloned().ok_or_else(nothing)?;
            next.region = *region;
            next
        }
        PlayOp::Match { matched } => {
            let mut next = was.cloned().ok_or_else(nothing)?;
            next.matched = *matched;
            next
        }
    };
    if let Some(region) = next.region {
        let shortest = next
            .b
            .as_ref()
            .map_or(next.a.seconds, |b| b.seconds.min(next.a.seconds));
        if let Some(problem) = region_problem(region, shortest) {
            return Err(problem);
        }
    }
    next.gains = gains(&next);
    next.serial = before.map_or(0, |before| before.serial) + 1;
    // What the pane said was about the asking before.
    next.heard = None;
    Ok(next)
}

fn started(
    project: &ProjectPath,
    was: Option<&Playback>,
    before: u64,
    listed: &[Listed],
    asked: &Asked,
) -> Result<Playback, String> {
    let a = match &asked.a {
        Some(id) => found(listed, id)?,
        None => listed
            .iter()
            .find(|one| one.sound.id.ends_with(":out"))
            .ok_or_else(|| {
                "there is nothing to play yet: run an analysis of kind `render` first, with \
                 the backend running"
                    .to_owned()
            })?,
    };
    let b = asked.b.as_ref().map(|id| found(listed, id)).transpose()?;
    if let Some(b) = b {
        if b.sound.id == a.sound.id {
            return Err(format!("A and B are both {}: give two sounds", a.sound.id));
        }
        if b.sound.rate != a.sound.rate {
            return Err(format!(
                "{} is at {} Hz and {} at {} Hz: two sounds are switched between in time only \
                 at one rate. Render both at the same `rate`",
                a.sound.id, a.sound.rate, b.sound.id, b.sound.rate
            ));
        }
    }
    if asked.hear == Side::B && b.is_none() {
        return Err("there is no B to hear: give a second sound (`--against`)".to_owned());
    }
    // The same sounds asked for again go on from where they are.
    let same = was.is_some_and(|was| {
        was.playing
            && was.a.id == a.sound.id
            && was.b.as_ref().map(|b| &b.id) == b.map(|b| &b.sound.id)
    });
    Ok(Playback {
        project: project.clone(),
        serial: 0,
        started: if same { before } else { before + 1 },
        playing: true,
        a: a.sound.clone(),
        b: b.map(|b| b.sound.clone()),
        hear: asked.hear,
        matched: asked.matched,
        gains: (1.0, 1.0),
        region: asked.region,
        heard: None,
    })
}

/// Keeps what a pane says of an asking, if it is still the one that
/// stands. Says whether it was.
pub fn heard(playback: &mut Option<Playback>, said: Heard) -> bool {
    match playback {
        Some(playback) if playback.serial == said.serial => {
            playback.heard = Some(said);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(id: &str, rate: u32, seconds: f64, rms: f64) -> Listed {
        Listed {
            sound: Sound {
                id: id.to_owned(),
                name: "drive".to_owned(),
                what: id.split(':').nth(1).unwrap().to_owned(),
                of: "guitar.wav".to_owned(),
                made: 0,
                stale: false,
                rate,
                seconds,
                full_scale: 1.0,
                peak: rms * 2.0,
                rms,
            },
            file: PathBuf::new(),
        }
    }

    fn start(a: Option<&str>, b: Option<&str>) -> PlayOp {
        PlayOp::Start(Asked {
            a: a.map(str::to_owned),
            b: b.map(str::to_owned),
            ..Asked::default()
        })
    }

    #[test]
    fn playing_starts_switches_matches_loops_and_stops() {
        let project: ProjectPath = "drive".parse().unwrap();
        let there = [
            listed("2:out", 48_000, 2.0, 0.2),
            listed("2:in", 48_000, 2.0, 0.05),
            listed("1:out", 44_100, 3.0, 0.1),
        ];
        // With nothing said: the newest render's output.
        let first = changed(&project, None, &there, &start(None, None)).unwrap();
        assert_eq!((first.a.id.as_str(), first.playing), ("2:out", true));
        assert_eq!((first.serial, first.started), (1, 1));

        let both = changed(
            &project,
            Some(&first),
            &there,
            &start(Some("2"), Some("2:in")),
        )
        .unwrap();
        assert_eq!(both.b.as_ref().unwrap().id, "2:in");
        // Another pair of sounds starts from the beginning.
        assert_eq!((both.serial, both.started), (2, 2));
        assert_eq!(both.gains, (1.0, 1.0));

        let matched = changed(
            &project,
            Some(&both),
            &there,
            &PlayOp::Match { matched: true },
        )
        .unwrap();
        assert_eq!(matched.gains, (0.25, 1.0));
        let on_b = changed(
            &project,
            Some(&matched),
            &there,
            &PlayOp::Hear { side: Side::B },
        )
        .unwrap();
        assert_eq!((on_b.hear, on_b.started, on_b.serial), (Side::B, 2, 4));
        let round = changed(
            &project,
            Some(&on_b),
            &there,
            &PlayOp::Loop {
                region: Some((0.5, 1.0)),
            },
        )
        .unwrap();
        assert_eq!(round.region, Some((0.5, 1.0)));
        // Asked again with the same sounds, it goes on.
        let again = changed(
            &project,
            Some(&round),
            &there,
            &start(Some("2:out"), Some("2:in")),
        )
        .unwrap();
        assert_eq!(again.started, 2);
        let stopped = changed(&project, Some(&again), &there, &PlayOp::Stop).unwrap();
        assert!(!stopped.playing);
        // And after a stop, from the beginning.
        let anew = changed(
            &project,
            Some(&stopped),
            &there,
            &start(Some("2:out"), Some("2:in")),
        )
        .unwrap();
        assert_eq!(anew.started, 3);
    }

    #[test]
    fn what_cannot_be_played_is_refused_in_words() {
        let project: ProjectPath = "drive".parse().unwrap();
        let there = [
            listed("2:out", 48_000, 2.0, 0.2),
            listed("2:in", 48_000, 2.0, 0.05),
            listed("1:out", 44_100, 3.0, 0.1),
        ];
        let refused =
            |was: Option<&Playback>, op: PlayOp| changed(&project, was, &there, &op).unwrap_err();
        assert!(
            changed(&project, None, &[], &start(None, None))
                .unwrap_err()
                .contains("run an analysis of kind `render` first")
        );
        assert!(refused(None, start(Some("9:out"), None)).contains("there is no sound `9:out`"));
        assert!(refused(None, start(Some("loud"), None)).contains("is not a sound"));
        assert!(refused(None, start(Some("2:out"), Some("2:out"))).contains("give two sounds"));
        assert!(refused(None, start(Some("2:out"), Some("1:out"))).contains("at one rate"));
        assert!(refused(None, PlayOp::Stop).contains("nothing has been asked to play"));
        let one = changed(&project, None, &there, &start(None, None)).unwrap();
        assert!(refused(Some(&one), PlayOp::Hear { side: Side::B }).contains("no B"));
        assert!(
            refused(
                Some(&one),
                PlayOp::Loop {
                    region: Some((1.0, 2.5))
                }
            )
            .contains("2.000 s long")
        );
        // What another project plays is not this one's.
        let other: ProjectPath = "amp".parse().unwrap();
        assert!(
            changed(&other, Some(&one), &there, &PlayOp::Stop)
                .unwrap_err()
                .contains("nothing has been asked")
        );
        // Started there, it is another start, counted on from this one's.
        let there_too = changed(&other, Some(&one), &there, &start(None, None)).unwrap();
        assert_eq!((there_too.serial, there_too.started), (2, 2));
    }

    #[test]
    fn what_a_pane_says_is_kept_only_for_the_asking_that_stands() {
        let project: ProjectPath = "drive".parse().unwrap();
        let there = [listed("2:out", 48_000, 2.0, 0.2)];
        let mut playback = Some(changed(&project, None, &there, &start(None, None)).unwrap());
        let said = |serial| Heard {
            serial,
            state: "playing".to_owned(),
            engine: "worklet".to_owned(),
            position: 0.4,
            said: None,
        };
        assert!(!heard(&mut playback, said(7)));
        assert!(playback.as_ref().unwrap().heard.is_none());
        assert!(heard(&mut playback, said(1)));
        assert_eq!(
            playback.as_ref().unwrap().heard.as_ref().unwrap().position,
            0.4
        );
    }
}
