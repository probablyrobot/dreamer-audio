//! The sound library: recordings and made sounds to play through a
//! circuit, shared by every project.
//!
//! A sound is its audio and a record of what it is: the instrument, how
//! it was captured, what voltage full scale stands for and what source
//! to model behind it, where it came from, under what licence, and a
//! hash of the file. The record is what keeps a guitar plugged straight
//! in from being mistaken for a piano at line level: the source model
//! changes what a circuit does with it.
//!
//! This is the record, its checks and the question a search asks. No
//! file is read here.

use serde::{Deserialize, Serialize};

use crate::circuit::{SOURCE_KINDS, Termination, Unit, parse_quantity};
use crate::parts::is_address;

/// The folder of the projects repository the library's files are in.
pub const DIRECTORY: &str = "sounds";

/// What plays.
pub const INSTRUMENTS: [(&str, &str); 9] = [
    ("guitar", "an electric or acoustic guitar"),
    ("bass", "a bass guitar"),
    ("piano", "a piano"),
    ("keys", "an electric piano, an organ, another keyboard"),
    ("drums", "drums and percussion"),
    ("voice", "singing or speech"),
    ("synth", "a synthesizer"),
    ("mix", "several instruments together: a finished piece"),
    ("test", "a test signal: a tone, noise, a sweep"),
];

/// How the sound was taken.
pub const CAPTURES: [(&str, &str); 4] = [
    (
        "di",
        "straight from the instrument's own output, as a pickup gives it: the source to model \
         is the pickup",
    ),
    (
        "line",
        "at line level, from a mixer, an interface or a finished recording",
    ),
    ("microphone", "by a microphone in a room: the room is in it"),
    ("made", "made here, not recorded"),
];

/// A licence a sound can be kept under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Licence {
    /// How it is written in a record.
    pub id: &'static str,
    pub name: &'static str,
    /// Whether whoever made the sound must be named (`by`).
    pub credit: bool,
    /// Other ways it is written.
    also: &'static [&'static str],
}

/// The licences a sound is kept under. All of them allow keeping a copy
/// and using it here; what else each allows is its own text's to say.
pub const LICENCES: [Licence; 14] = [
    Licence {
        id: "own",
        name: "your own: you made or recorded it",
        credit: false,
        also: &["mine", "self"],
    },
    Licence {
        id: "made",
        name: "made here, by the signal generator or by the app",
        credit: false,
        also: &["generated"],
    },
    Licence {
        id: "PD",
        name: "in the public domain",
        credit: false,
        also: &["public domain", "public-domain", "publicdomain", "pdm"],
    },
    Licence {
        id: "CC0-1.0",
        name: "Creative Commons Zero 1.0: no rights reserved",
        credit: false,
        also: &["cc0", "cc-0", "cc zero"],
    },
    Licence {
        id: "CC-BY-4.0",
        name: "Creative Commons Attribution 4.0",
        credit: true,
        also: &["cc-by", "cc by", "cc by 4.0", "cc-by 4.0"],
    },
    Licence {
        id: "CC-BY-3.0",
        name: "Creative Commons Attribution 3.0",
        credit: true,
        also: &["cc by 3.0", "cc-by 3.0"],
    },
    Licence {
        id: "CC-BY-SA-4.0",
        name: "Creative Commons Attribution-ShareAlike 4.0",
        credit: true,
        also: &["cc-by-sa", "cc by-sa", "cc by-sa 4.0"],
    },
    Licence {
        id: "CC-BY-SA-3.0",
        name: "Creative Commons Attribution-ShareAlike 3.0",
        credit: true,
        also: &["cc by-sa 3.0"],
    },
    Licence {
        id: "CC-BY-NC-4.0",
        name: "Creative Commons Attribution-NonCommercial 4.0",
        credit: true,
        also: &["cc-by-nc", "cc by-nc", "cc by-nc 4.0"],
    },
    Licence {
        id: "CC-BY-NC-3.0",
        name: "Creative Commons Attribution-NonCommercial 3.0",
        credit: true,
        also: &["cc by-nc 3.0"],
    },
    Licence {
        id: "CC-BY-NC-SA-4.0",
        name: "Creative Commons Attribution-NonCommercial-ShareAlike 4.0",
        credit: true,
        also: &["cc-by-nc-sa", "cc by-nc-sa", "cc by-nc-sa 4.0"],
    },
    Licence {
        id: "CC-BY-ND-4.0",
        name: "Creative Commons Attribution-NoDerivatives 4.0",
        credit: true,
        also: &["cc-by-nd", "cc by-nd", "cc by-nd 4.0"],
    },
    Licence {
        id: "CC-BY-NC-ND-4.0",
        name: "Creative Commons Attribution-NonCommercial-NoDerivatives 4.0",
        credit: true,
        also: &["cc-by-nc-nd", "cc by-nc-nd", "cc by-nc-nd 4.0"],
    },
    Licence {
        id: "permission",
        name: "kept with the permission of whoever holds the rights, named in `by`",
        credit: true,
        also: &["with permission", "licensed"],
    },
];

/// Why a sound said to be under `text`, made by `by`, cannot be kept, if
/// it cannot: asked before a sound is read, and before one is fetched.
pub fn keeping_problem(text: &str, by: &str) -> Option<String> {
    match licence(text) {
        Err(problem) => Some(problem),
        Ok(found) if found.credit && by.trim().is_empty() => Some(format!(
            "{} wants whoever made the sound named: say who in `by`",
            found.id
        )),
        Ok(_) => None,
    }
}

/// The licence a text names, or why a sound cannot be kept under it.
pub fn licence(text: &str) -> Result<&'static Licence, String> {
    let wanted = text.trim().to_ascii_lowercase();
    let known = || {
        LICENCES
            .iter()
            .map(|licence| licence.id)
            .collect::<Vec<_>>()
            .join(", ")
    };
    if wanted.is_empty() || matches!(wanted.as_str(), "unknown" | "none" | "?" | "unclear") {
        return Err(format!(
            "its licence is not known, and a sound is kept only under a licence that allows \
             keeping it. Find what the source says and give it as one of: {}",
            known()
        ));
    }
    if matches!(
        wanted.as_str(),
        "all rights reserved"
            | "all-rights-reserved"
            | "arr"
            | "proprietary"
            | "copyright"
            | "copyrighted"
            | "commercial"
    ) {
        return Err(format!(
            "`{}` does not allow keeping a copy. If whoever holds the rights has allowed it, \
             the licence is `permission` and `by` says who",
            text.trim()
        ));
    }
    LICENCES
        .iter()
        .find(|licence| {
            licence.id.eq_ignore_ascii_case(&wanted) || licence.also.contains(&wanted.as_str())
        })
        .ok_or_else(|| {
            format!(
                "`{}` is not a licence this knows to allow keeping a sound: give one of {}",
                text.trim(),
                known()
            )
        })
}

/// One sound of the library.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sound {
    /// What it is called: small letters, digits, `-` and `_`.
    pub name: String,
    pub instrument: String,
    pub capture: String,
    /// The voltage a full-scale sample stands for, as written: `1V`.
    pub full_scale: String,
    /// The source to model behind it: a pickup with its resistance and
    /// inductance, a line output. None: the circuit's own input port's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Termination>,
    pub seconds: f64,
    /// Samples a second, and how many channels the file has.
    pub rate: u32,
    pub channels: u32,
    /// Where it came from: an address, or the name of the file it was
    /// added from, or what made it.
    pub from: String,
    pub licence: String,
    /// Whoever made it, where the licence wants them named.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// The day it was added or fetched.
    pub added: String,
    /// SHA-256 of the file, in hexadecimal, and its size in bytes.
    pub hash: String,
    pub size: u64,
    /// The file's name in `sounds/`; empty for one the app makes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// The longest a line of a record is.
const LONGEST: usize = 300;

/// What is wrong with a name for a sound, if anything.
pub fn name_problem(name: &str) -> Option<String> {
    let fine = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
        && name.starts_with(|c: char| c.is_ascii_alphanumeric());
    (!fine).then(|| {
        format!(
            "`{name}` is not a name for a sound: small letters, digits, `-` and `_`, starting \
             with a letter or a digit, at most 64"
        )
    })
}

fn line_problem(what: &str, text: &str) -> Option<String> {
    if text.chars().any(char::is_control) {
        return Some(format!("{what} is one line of text"));
    }
    (text.chars().count() > LONGEST).then(|| format!("{what} is at most {LONGEST} characters"))
}

impl Sound {
    /// Whether it was fetched from an address, and so can be again.
    pub fn fetched(&self) -> bool {
        is_address(&self.from)
    }

    /// What full scale stands for, in volts.
    pub fn volts(&self) -> Option<f64> {
        parse_quantity(&self.full_scale, Unit::Volt).filter(|volts| *volts > 0.0)
    }

    /// What is wrong with the record, a line for each. One read back
    /// from the database is used only if this is empty: its file's name
    /// becomes a path and its address a link.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        problems.extend(name_problem(&self.name));
        if !INSTRUMENTS.iter().any(|(name, _)| *name == self.instrument) {
            problems.push(format!(
                "`{}` is not an instrument: {}",
                self.instrument,
                INSTRUMENTS.map(|(name, _)| name).join(", ")
            ));
        }
        if !CAPTURES.iter().any(|(name, _)| *name == self.capture) {
            problems.push(format!(
                "`{}` is not how a sound is captured: {}",
                self.capture,
                CAPTURES.map(|(name, _)| name).join(", ")
            ));
        }
        if self.volts().is_none() {
            problems.push(format!(
                "`{}` is not what full scale stands for: a voltage, like `1V` or `250mV`",
                self.full_scale
            ));
        }
        if let Some(source) = &self.source {
            if !SOURCE_KINDS.contains(&source.kind.as_str()) {
                problems.push(format!(
                    "`{}` is not a source: {}",
                    source.kind,
                    SOURCE_KINDS.join(", ")
                ));
            }
            if source.kind != "ideal" && source.resistance.is_none() {
                problems.push(format!(
                    "a {} source needs its resistance, like `{}`",
                    source.kind,
                    if source.kind == "pickup" { "6k" } else { "100" }
                ));
            }
            for (what, written, unit) in [
                ("resistance", &source.resistance, Unit::Ohm),
                ("inductance", &source.inductance, Unit::Henry),
                ("capacitance", &source.capacitance, Unit::Farad),
            ] {
                if let Some(written) = written
                    && parse_quantity(written, unit).is_none_or(|value| value < 0.0)
                {
                    problems.push(format!("the source's {what} `{written}` is not one"));
                }
            }
        }
        match licence(&self.licence) {
            Err(problem) => problems.push(problem),
            Ok(found) => {
                if found.id != self.licence {
                    problems.push(format!(
                        "the licence is written `{}`, not `{}`",
                        found.id, self.licence
                    ));
                }
                if let Some(problem) = keeping_problem(&self.licence, &self.by) {
                    problems.push(problem);
                }
            }
        }
        for (what, text) in [
            ("where it came from", &self.from),
            ("who made it", &self.by),
            ("the note", &self.note),
        ] {
            problems.extend(line_problem(what, text));
        }
        if self.from.contains("://") && !is_address(&self.from) {
            problems.push(format!("`{}` is not an address", self.from));
        }
        if !self.file.is_empty() {
            let (stem, extension) = self.file.rsplit_once('.').unwrap_or((&self.file, ""));
            if stem != self.name || !matches!(extension, "wav" | "flac") {
                problems.push(format!(
                    "its file is `{0}.wav` or `{0}.flac` in `{DIRECTORY}/`, not `{1}`",
                    self.name, self.file
                ));
            }
            let hex = self.hash.len() == 64
                && self
                    .hash
                    .chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
            if !hex {
                problems.push("its hash is not a SHA-256 in hexadecimal".to_owned());
            }
        }
        if !(self.seconds.is_finite() && self.seconds >= 0.0) || self.rate == 0 {
            problems.push("its length and rate are not those of a sound".to_owned());
        }
        problems
    }

    /// The source in words: `pickup 6k 2.5H 500p`, or nothing.
    pub fn source_said(&self) -> String {
        match &self.source {
            None => String::new(),
            Some(source) => [
                Some(source.kind.clone()),
                source.resistance.clone(),
                source.inductance.as_ref().map(|value| format!("{value}H")),
                source.capacitance.clone(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" "),
        }
    }

    /// One line of a list:
    /// `strat-chords  guitar, di: 6.00 s, full scale 1V, pickup 6k 2.5H 500p; CC-BY-4.0, by A. Player`.
    pub fn line(&self) -> String {
        let mut line = format!(
            "{}  {}, {}: {:.2} s, full scale {}",
            self.name, self.instrument, self.capture, self.seconds, self.full_scale
        );
        let source = self.source_said();
        if !source.is_empty() {
            line.push_str(&format!(", {source}"));
        }
        line.push_str(&format!("; {}", self.licence));
        if !self.by.is_empty() {
            line.push_str(&format!(", by {}", self.by));
        }
        line
    }

    /// Everything about it, a line for each thing.
    pub fn text(&self) -> String {
        let mut lines = vec![
            self.name.clone(),
            format!("  instrument: {}", self.instrument),
            format!("  captured: {}", self.capture),
            format!(
                "  sound: {:.2} s, {} Hz, {} channel{}",
                self.seconds,
                self.rate,
                self.channels,
                if self.channels == 1 { "" } else { "s" }
            ),
            format!("  full scale: {}", self.full_scale),
        ];
        let source = self.source_said();
        lines.push(format!(
            "  source: {}",
            if source.is_empty() {
                "the circuit's own input"
            } else {
                &source
            }
        ));
        lines.push(format!("  from: {}", self.from));
        let named = licence(&self.licence).map_or("", |licence| licence.name);
        lines.push(format!("  licence: {} ({named})", self.licence));
        if !self.by.is_empty() {
            lines.push(format!("  by: {}", self.by));
        }
        lines.push(format!("  added: {}", self.added));
        if self.file.is_empty() {
            lines.push("  file: none: the app makes it".to_owned());
        } else {
            lines.push(format!(
                "  file: {DIRECTORY}/{}, {} bytes",
                self.file, self.size
            ));
            lines.push(format!("  sha256: {}", self.hash));
        }
        if !self.note.is_empty() {
            lines.push(format!("  note: {}", self.note));
        }
        lines.join("\n") + "\n"
    }

    /// Whether it answers a search: every word of `text` is in its name,
    /// instrument, capture, source, origin, maker or note, and it is of
    /// the instrument asked for.
    pub fn matches(&self, text: &str, instrument: Option<&str>) -> bool {
        if instrument.is_some_and(|wanted| wanted != self.instrument) {
            return false;
        }
        let all = format!(
            "{} {} {} {} {} {} {}",
            self.name,
            self.instrument,
            self.capture,
            self.source_said(),
            self.from,
            self.by,
            self.note
        )
        .to_lowercase();
        text.to_lowercase()
            .split_whitespace()
            .all(|word| all.contains(word))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound() -> Sound {
        Sound {
            name: "strat-chords".to_owned(),
            instrument: "guitar".to_owned(),
            capture: "di".to_owned(),
            full_scale: "1V".to_owned(),
            source: Some(Termination {
                kind: "pickup".to_owned(),
                resistance: Some("6k".to_owned()),
                inductance: Some("2.5".to_owned()),
                capacitance: Some("500p".to_owned()),
                ..Termination::default()
            }),
            seconds: 6.0,
            rate: 48_000,
            channels: 1,
            from: "https://sounds.example/strat.wav".to_owned(),
            licence: "CC-BY-4.0".to_owned(),
            by: "A. Player".to_owned(),
            added: "2026-12-26".to_owned(),
            hash: "0".repeat(64),
            size: 576_044,
            file: "strat-chords.wav".to_owned(),
            note: String::new(),
        }
    }

    #[test]
    fn a_licence_is_one_that_allows_keeping_the_sound() {
        for (written, id) in [
            ("CC0-1.0", "CC0-1.0"),
            ("cc0", "CC0-1.0"),
            ("CC BY 4.0", "CC-BY-4.0"),
            ("cc-by-sa", "CC-BY-SA-4.0"),
            ("Public Domain", "PD"),
            ("own", "own"),
            ("permission", "permission"),
        ] {
            assert_eq!(licence(written).unwrap().id, id, "{written}");
        }
        for unknown in ["", "  ", "unknown", "none"] {
            let refused = licence(unknown).unwrap_err();
            assert!(refused.contains("its licence is not known"), "{refused}");
            assert!(refused.contains("CC0-1.0"), "{refused}");
        }
        let refused = licence("All rights reserved").unwrap_err();
        assert!(
            refused.contains("does not allow keeping a copy"),
            "{refused}"
        );
        let refused = licence("WTFPL").unwrap_err();
        assert!(
            refused.contains("`WTFPL` is not a licence this knows"),
            "{refused}"
        );
    }

    #[test]
    fn a_record_is_checked_before_it_is_kept_or_used() {
        assert_eq!(sound().problems(), Vec::<String>::new());
        let wrong = |change: fn(&mut Sound), said: &str| {
            let mut sound = sound();
            change(&mut sound);
            let problems = sound.problems();
            assert!(
                problems.iter().any(|problem| problem.contains(said)),
                "{said}: {problems:?}"
            );
        };
        wrong(
            |s| s.name = "../strat".to_owned(),
            "is not a name for a sound",
        );
        wrong(|s| s.name = "Strat".to_owned(), "is not a name for a sound");
        wrong(
            |s| s.instrument = "kazoo".to_owned(),
            "is not an instrument",
        );
        wrong(
            |s| s.capture = "phone".to_owned(),
            "is not how a sound is captured",
        );
        wrong(
            |s| s.full_scale = "loud".to_owned(),
            "is not what full scale stands for",
        );
        wrong(
            |s| s.full_scale = "0V".to_owned(),
            "is not what full scale stands for",
        );
        wrong(
            |s| s.source.as_mut().unwrap().kind = "amp".to_owned(),
            "is not a source",
        );
        wrong(
            |s| s.source.as_mut().unwrap().inductance = Some("lots".to_owned()),
            "the source's inductance",
        );
        wrong(|s| s.licence = String::new(), "its licence is not known");
        wrong(|s| s.licence = "cc-by".to_owned(), "is written `CC-BY-4.0`");
        // A licence that asks for a name has one.
        wrong(
            |s| s.by = String::new(),
            "wants whoever made the sound named",
        );
        wrong(
            |s| s.from = "ftp://sounds.example/x".to_owned(),
            "is not an address",
        );
        wrong(|s| s.from = "a\nb".to_owned(), "is one line of text");
        // The file is the name's, in the library's folder, and nowhere else.
        wrong(
            |s| s.file = "../../etc/passwd".to_owned(),
            "its file is `strat-chords.wav`",
        );
        wrong(
            |s| s.file = "strat-chords.exe".to_owned(),
            "its file is `strat-chords.wav`",
        );
        wrong(|s| s.hash = "abc".to_owned(), "is not a SHA-256");
        wrong(|s| s.rate = 0, "are not those of a sound");
    }

    #[test]
    fn a_sound_is_said_and_found() {
        let sound = sound();
        assert_eq!(
            sound.line(),
            "strat-chords  guitar, di: 6.00 s, full scale 1V, pickup 6k 2.5H 500p; CC-BY-4.0, \
             by A. Player"
        );
        let text = sound.text();
        assert!(text.contains("  licence: CC-BY-4.0 (Creative Commons Attribution 4.0)\n"));
        assert!(text.contains("  file: sounds/strat-chords.wav, 576044 bytes\n"));
        assert!(sound.fetched());
        assert_eq!(sound.volts(), Some(1.0));
        assert!(sound.matches("", None));
        assert!(sound.matches("strat pickup", Some("guitar")));
        assert!(sound.matches("PLAYER", None));
        assert!(!sound.matches("strat", Some("piano")));
        assert!(!sound.matches("strat humbucker", None));
    }
}
