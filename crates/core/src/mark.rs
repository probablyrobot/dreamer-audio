//! How a part's heat is marked, wherever the part is shown: one scale
//! and one mark, for the schematic, the board and the box alike. No I/O.
//!
//! The scale is the share of what a part may take as it is mounted: its
//! watts over the watts that would bring it to its limit. It has five
//! steps ([`BANDS`]), each a colour. What a colour cannot say alone is
//! said in the mark as well: a part near its limit or over it has a
//! sign and a word before its watts and a heavier outline, and one with
//! no rating on record has a question mark and a dashed outline.
//!
//! A part is judged once. Its watts and its rating come from the heat of
//! the parts ([`crate::heat`]); where the project has a board or a box,
//! its temperature comes from there ([`crate::thermal`]), and its state
//! and its share are the worse of the two.

use std::fmt::Write as _;

use serde::Serialize;

use crate::circuit::Circuit;
use crate::heat::{Heat, Kept, degrees, resistance};
use crate::results::eng;
use crate::scene::esc;
use crate::symbol::n;
use crate::thermal::Thermal;

/// Where a step of the scale ends, as a share of what a part may take:
/// under a quarter, to a half, to three quarters, to all of it, and
/// over.
pub const BANDS: [f64; 4] = [0.25, 0.5, 0.75, 1.0];

/// A part that is fine and uses less than this share of what it may
/// take is not marked: a hundredth.
pub const QUIET: f64 = 0.01;

/// The colour of each step on the display, the coolest first: the
/// stylesheet's `--heat-0` to `--heat-4`.
pub const COLOURS: [&str; 5] = ["#5f8fc0", "#3fae96", "#d1a41a", "#ec7a26", "#f0483e"];

/// The same steps on a white sheet, where those would be too pale to
/// read: each 5:1 or more against white.
pub const ON_PAPER: [&str; 5] = ["#2f6da8", "#0f7d68", "#8a6a00", "#b0530a", "#c8281e"];

/// Which step a share is in.
pub fn band(share: f64) -> usize {
    BANDS
        .iter()
        .position(|end| share <= *end * (1.0 + 1e-9))
        .unwrap_or(BANDS.len())
}

/// A share as it is read out: whole per cent, and what would round to
/// none of something that is there is said to be under one.
pub fn percent(share: f64) -> String {
    if share > 0.0 && share < 0.005 {
        "under 1 %".to_owned()
    } else {
        format!("{:.0} %", share * 100.0)
    }
}

/// One part's mark.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Mark {
    #[serde(rename = "ref")]
    pub reference: String,
    /// What it dissipates: the more of at rest and under the signal.
    pub power: f64,
    /// What it may dissipate as it is mounted, in this air.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed: Option<f64>,
    /// `power` over `allowed`; none where no record says what it may.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<f64>,
    /// The step of the scale its share is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub band: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    /// The heatsink it is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sink: Option<String>,
    /// `fine`, `warm` (near what it may take), `over` or `unknown`.
    pub state: &'static str,
    /// Which judgement its share and its state are: `in room air`, as
    /// the heat of the parts finds it, or `as mounted in this box` or
    /// `as mounted on this board`, as the heat there does. The worse of
    /// the two is the one that is shown.
    pub judged: &'static str,
    /// Its mark in one line: its sign, its watts and its share.
    pub brief: String,
    /// What its whole mark says, a line each.
    pub lines: Vec<String>,
    /// Everything said of it, for whoever points at it.
    pub text: String,
}

/// Something that takes heat away: a heatsink, the box, its vents.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Away {
    /// `heatsink`, `box` or `vents`.
    pub what: &'static str,
    pub name: String,
    /// What it takes and how warm that makes it.
    pub text: String,
    /// The same in figures, for a legend.
    pub short: String,
    /// Whether its figures are an estimate of ours, and not a maker's or
    /// a measurement.
    pub estimate: bool,
    /// `fine`, `warm`, `over` or `unknown`.
    pub state: &'static str,
    /// The rise over the room it gives, in kelvin, where that is found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rise: Option<f64>,
}

/// A step of the scale, for a legend.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub colour: &'static str,
    pub said: String,
}

/// A sign of the scale, for a legend.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sign {
    pub state: &'static str,
    pub sign: &'static str,
    pub word: &'static str,
    pub said: String,
}

/// What the heat comes to, in words: said before anything is marked.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Verdict {
    /// `fine`, `warm` or `over`: the worst of the parts, the heatsinks
    /// and the box.
    pub state: &'static str,
    /// What leads: that all is cool, or what is over and what is near.
    pub lead: String,
    /// The figures that matter, a few words each: the watts, the air
    /// inside against the room, the outside against what may be
    /// touched, the hottest part and its share.
    pub figures: Vec<String>,
    /// All of it in a line.
    pub text: String,
    /// The step of the scale the box's outside is drawn in, where there
    /// is a box: its rise, of the rise to what may be touched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside: Option<usize>,
}

/// The heat of a circuit as it is marked.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Marks {
    pub verdict: Verdict,
    /// The parts that dissipate, the warmest first.
    pub parts: Vec<Mark>,
    pub away: Vec<Away>,
    /// What the scale is of, in a line.
    pub scale: &'static str,
    pub steps: Vec<Step>,
    pub signs: Vec<Sign>,
    /// What the figures are for: the signal and its level, the
    /// supplies, the air.
    pub conditions: Vec<String>,
    /// How many parts take so little of what they may that they are not
    /// marked: under [`QUIET`] of it, and `fine`.
    pub quiet: usize,
    /// That, as a legend says it, if there are any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quiet_said: Option<String>,
    /// Whether the circuit has changed since the run these are from:
    /// every figure is then said to be what it was.
    pub stale: bool,
}

/// A rise over the room as it is said: `+18 K`, and `+0 K` for none.
fn rise_said(rise: f64) -> String {
    let rise = rise.round();
    format!("{:+.0} K", if rise == 0.0 { 0.0 } else { rise })
}

/// The verdict: what is over and what is near where anything is, and
/// that all is cool where nothing is; then the figures either way.
fn verdict(
    heat: &Heat,
    thermal: Option<&Thermal>,
    shares: &[(String, f64, f64, f64, &'static str)],
    unrated: usize,
    away: &[Away],
    stale: bool,
) -> Verdict {
    let room = heat.ambient;
    let mut ranked: Vec<&(String, f64, f64, f64, &'static str)> = shares.iter().collect();
    ranked.sort_by(|a, b| b.2.total_cmp(&a.2));
    let one = |(reference, power, share, allowed, _): &(String, f64, f64, f64, &'static str)| {
        format!(
            "{reference} {}, {} of {}",
            eng(*power, "W"),
            percent(*share),
            eng(*allowed, "W")
        )
    };
    // The few worst of a state, and how many more there are.
    let listed = |state: &str| -> Option<String> {
        let of: Vec<String> = ranked
            .iter()
            .filter(|part| part.4 == state)
            .map(|part| one(part))
            .collect();
        if of.is_empty() {
            return None;
        }
        let mut said = of.iter().take(3).cloned().collect::<Vec<_>>().join("; ");
        if of.len() > 3 {
            let _ = write!(said, "; and {} more", of.len() - 3);
        }
        Some(said)
    };
    let enclosure = thermal.and_then(|thermal| thermal.enclosure.as_ref());
    let mut over: Vec<String> = Vec::new();
    let mut near: Vec<String> = Vec::new();
    if let Some(warm) = enclosure {
        let said = format!(
            "the box's outside {} of the {} that may be touched",
            degrees(warm.surface),
            degrees(warm.touch)
        );
        match warm.state {
            "over" => over.push(said),
            "warm" => near.push(said),
            _ => {}
        }
    }
    for sink in away.iter().filter(|away| away.what == "heatsink") {
        let said = format!("heatsink {} ({})", sink.name, sink.short);
        match sink.state {
            "over" => over.push(said),
            "warm" => near.push(said),
            _ => {}
        }
    }
    over.extend(listed("over"));
    near.extend(listed("warm"));
    let state = if !over.is_empty() {
        "over"
    } else if !near.is_empty() {
        "warm"
    } else {
        "fine"
    };
    let mut lead = String::new();
    if !over.is_empty() {
        let _ = write!(lead, "▲ over: {}", over.join("; "));
    }
    if !near.is_empty() {
        if !lead.is_empty() {
            lead.push_str(". ");
        }
        let _ = write!(lead, "△ near: {}", near.join("; "));
    }
    if lead.is_empty() {
        lead = if stale {
            "All was cool: nothing was near what it may take".to_owned()
        } else {
            "All cool: nothing is near what it may take".to_owned()
        };
    }
    if unrated > 0 {
        let _ = write!(
            lead,
            "{} {unrated} part{} without a rating {} not judged",
            if state == "fine" { ";" } else { "." },
            if unrated == 1 { "" } else { "s" },
            if unrated == 1 { "is" } else { "are" },
        );
    }
    let mut figures = Vec::new();
    match enclosure {
        Some(warm) => {
            figures.push(format!("{} in the box", eng(warm.power, "W")));
            figures.push(format!(
                "air inside {}, {} over the room",
                degrees(warm.air),
                rise_said(warm.air - room)
            ));
            figures.push(format!(
                "outside {} of the {} that may be touched",
                degrees(warm.surface),
                degrees(warm.touch)
            ));
        }
        None => {
            figures.push(format!("{} in all", eng(heat.total, "W")));
            figures.push(format!("room {}", degrees(room)));
        }
    }
    if let Some(hottest) = ranked.first() {
        figures.push(format!("hottest {}", one(hottest)));
    }
    let mut text = lead.clone();
    for figure in &figures {
        let _ = write!(text, " · {figure}");
    }
    if stale {
        text = format!("Before the circuit was changed: {text}");
    }
    Verdict {
        state,
        lead,
        figures,
        text,
        outside: enclosure.map(|warm| {
            band(if warm.touch > room {
                ((warm.surface - room) / (warm.touch - room)).max(0.0)
            } else {
                0.0
            })
        }),
    }
}

/// The sign before a part's watts, and the word after it.
pub fn sign_of(state: &str) -> (&'static str, &'static str) {
    match state {
        "warm" => ("△", "near"),
        "over" => ("▲", "over"),
        "unknown" => ("?", ""),
        _ => ("", ""),
    }
}

fn worse(one: &'static str, other: &'static str) -> &'static str {
    let rank = |state: &str| match state {
        "over" => 3,
        "warm" => 2,
        "fine" => 1,
        _ => 0,
    };
    if rank(other) > rank(one) { other } else { one }
}

/// What the figures are for.
fn conditions(circuit: &Circuit, heat: &Heat, kept: &Kept) -> Vec<String> {
    let mut said = Vec::new();
    said.push(match (&kept.signal, heat.under_signal) {
        (Some(signal), true) => {
            let levels = if kept.levels.is_empty() {
                crate::heat::LEVELS.to_vec()
            } else {
                kept.levels.clone()
            };
            let levels: Vec<String> = levels.iter().map(|level| percent(*level)).collect();
            format!(
                "at rest and under signal, the more of the two: {}, at {} of its level, the worst \
                 for each part",
                signal_said(signal),
                levels.join(", ")
            )
        }
        (Some(_), false) => {
            "at rest only: a signal is said, and no run under it has been made".to_owned()
        }
        _ => "at rest only: no signal is said".to_owned(),
    });
    let supplies: Vec<String> = circuit
        .ports
        .iter()
        .filter(|port| port.kind == "supply")
        .map(|port| match &port.voltage {
            Some(volts) => format!("{} at {volts} V", port.name),
            None => format!("{} at no voltage said", port.name),
        })
        .collect();
    said.push(if supplies.is_empty() {
        "no supply".to_owned()
    } else {
        format!(
            "{} {}",
            if supplies.len() == 1 {
                "supply"
            } else {
                "supplies"
            },
            supplies.join(", ")
        )
    });
    said.push(format!("air at {}", degrees(heat.ambient)));
    said
}

fn signal_said(signal: &crate::analysis::Signal) -> String {
    use crate::analysis::Signal;
    match signal {
        Signal::Sine {
            frequency,
            amplitude,
        } => format!("a sine of {amplitude} V peak at {frequency} Hz"),
        Signal::TwoTone { amplitude, .. } => format!("two sines of {amplitude} V peak each"),
        Signal::Burst { amplitude, .. } => format!("a burst of {amplitude} V peak"),
        Signal::Step { .. } => "a step".to_owned(),
        Signal::Clip { file, .. } => format!("the clip {file}"),
        Signal::Sound { name, .. } => format!("the sound {name}"),
        Signal::Generator(_) => "what the generator is set to".to_owned(),
    }
}

/// The marks of a circuit's heat, from the heat of its parts and, where
/// the project has a board or a box, from the heat there.
pub fn marks(
    circuit: &Circuit,
    heat: &Heat,
    thermal: Option<&Thermal>,
    kept: &Kept,
    stale: bool,
) -> Marks {
    let room = heat.ambient;
    let was = if stale { "was " } else { "" };
    let mut parts = Vec::new();
    let mut quiet = 0;
    // Every part with a share, marked or not: its reference, watts,
    // share, what it may take and its state.
    let mut shares: Vec<(String, f64, f64, f64, &'static str)> = Vec::new();
    let mut unrated = 0;
    for part in &heat.parts {
        let there = thermal.and_then(|thermal| {
            thermal
                .parts
                .iter()
                .find(|known| known.reference == part.reference)
        });
        // Its temperature where its heat goes, if that is found.
        let temperature = there
            .and_then(|there| there.temperature)
            .or(part.junction)
            .or(part.case);
        let limit = part.limit.or(there.and_then(|there| there.limit));
        // Two judgements of one part: in the room's air, by its record
        // alone, and as it is mounted, by the heat on the board and in
        // the box. The worse is shown, and which it was is said.
        let mounted = if thermal.is_some_and(|thermal| thermal.enclosure.is_some()) {
            "as mounted in this box"
        } else {
            "as mounted on this board"
        };
        let mut judged = "in room air";
        let mut share = part.share;
        if let (Some(there), Some(limit)) = (there.and_then(|there| there.temperature), limit)
            && limit > room
        {
            let by_rise = (there - room) / (limit - room);
            if share.is_none_or(|share| by_rise > share) {
                judged = mounted;
            }
            share = Some(share.map_or(by_rise, |share| share.max(by_rise)));
        }
        let mut state = part.state;
        if let Some(there) = there {
            let both = worse(state, there.state);
            if both != state {
                judged = mounted;
            }
            state = both;
        }
        // A share is of a rating: with none there is none.
        let allowed = share
            .filter(|share| *share > 0.0)
            .map(|share| part.power / share)
            .or(part.allowed);
        match (share, allowed) {
            (Some(share), Some(allowed)) => {
                shares.push((part.reference.clone(), part.power, share, allowed, state));
            }
            _ => unrated += 1,
        }
        // A part that takes next to nothing of what it may has nothing
        // to say.
        if state == "fine" && share.is_some_and(|share| share < QUIET) {
            quiet += 1;
            continue;
        }
        let (sign, word) = sign_of(state);
        let mut first = String::new();
        if !sign.is_empty() {
            let _ = write!(first, "{sign} ");
        }
        if !word.is_empty() {
            let _ = write!(first, "{word} ");
        }
        let _ = write!(first, "{was}{}", eng(part.power, "W"));
        match (share, allowed) {
            (Some(share), Some(allowed)) => {
                let _ = write!(first, " · {} of {}", percent(share), eng(allowed, "W"));
            }
            _ => first.push_str(" · no rating"),
        }
        let mut lines = vec![first];
        let mut second = String::new();
        if let Some(sink) = &part.sink {
            let _ = write!(second, "→ {sink}");
        }
        if let Some(temperature) = temperature {
            if !second.is_empty() {
                second.push_str(" · ");
            }
            let _ = write!(second, "{was}{}", degrees(temperature));
            if let Some(limit) = limit {
                let _ = write!(second, " of {}", degrees(limit));
            }
        }
        if !second.is_empty() {
            lines.push(second);
        }
        // Which judgement it is, where there are two to tell apart.
        if there.is_some() && share.is_some() {
            lines.push(format!("judged {judged}"));
        }
        let mut brief = String::new();
        if !sign.is_empty() {
            let _ = write!(brief, "{sign} ");
        }
        let _ = write!(brief, "{was}{}", eng(part.power, "W"));
        if let Some(share) = share {
            let _ = write!(brief, " · {}", percent(share));
        }
        let mut text = part.text.clone();
        if let Some(there) = there {
            let _ = write!(text, "\n{}", there.text);
        }
        if stale {
            text = format!(
                "From a run of the circuit before it was changed: nothing here is of the circuit \
                 as it is now.\n{text}"
            );
        }
        parts.push(Mark {
            reference: part.reference.clone(),
            power: part.power,
            allowed,
            share,
            band: share.map(band),
            temperature,
            limit,
            sink: part.sink.clone(),
            state,
            judged,
            brief,
            lines,
            text,
        });
    }

    let mut away = Vec::new();
    for sink in &heat.sinks {
        let there =
            thermal.and_then(|thermal| thermal.sinks.iter().find(|known| known.name == sink.name));
        let temperature = there
            .and_then(|there| there.temperature)
            .or(sink.temperature);
        let rise = temperature.map(|temperature| temperature - room);
        let mut text = format!("{} takes {}", sink.devices.join(", "), eng(sink.power, "W"));
        if sink.devices.is_empty() {
            text = "nothing is on it".to_owned();
        }
        match (sink.rth, rise, temperature) {
            (Some(rth), Some(rise), Some(temperature)) => {
                let _ = write!(
                    text,
                    "; at {} it is {:.0} K over the room, at about {}",
                    resistance(rth),
                    rise,
                    degrees(temperature)
                );
            }
            (Some(rth), ..) => {
                let _ = write!(text, "; at {}", resistance(rth));
            }
            _ => text.push_str("; its resistance to the air is not said, so no rise is found"),
        }
        if let Some(into) = there.map(|there| there.into.as_str()) {
            let _ = write!(text, ", into {into}");
        }
        let mut short = format!("{} · {}", sink.devices.join(", "), eng(sink.power, "W"));
        if let (Some(rth), Some(rise), Some(temperature)) = (sink.rth, rise, temperature) {
            let _ = write!(
                short,
                " · {} · {was}+{:.0} K → {}",
                resistance(rth),
                rise,
                degrees(temperature)
            );
        } else {
            short.push_str(" · no K/W said");
        }
        away.push(Away {
            what: "heatsink",
            name: sink.name.clone(),
            text,
            short,
            estimate: sink.rth.is_some(),
            state: sink.state,
            rise: rise.filter(|_| sink.rth.is_some()),
        });
    }
    if let Some(thermal) = thermal {
        if let Some(warm) = &thermal.enclosure {
            away.push(Away {
                what: "box",
                name: warm.about.clone(),
                text: format!(
                    "{} ends up in it; the air inside at {}, the outside at {} ({:.0} K over the \
                     room), of {} at most where it is touched",
                    eng(warm.power, "W"),
                    degrees(warm.air),
                    degrees(warm.surface),
                    warm.surface - room,
                    degrees(warm.touch)
                ),
                short: format!(
                    "{} in it · {was}air inside {} · outside {} (+{:.0} K) of {}",
                    eng(warm.power, "W"),
                    degrees(warm.air),
                    degrees(warm.surface),
                    warm.surface - room,
                    degrees(warm.touch)
                ),
                estimate: true,
                state: warm.state,
                rise: Some(warm.surface - room),
            });
            away.push(match &warm.vents {
                Some(vents) => Away {
                    what: "vents",
                    name: format!("{:.1} cm²", vents.area),
                    text: format!(
                        "carry {} of that to the room, taken as half inlets and half outlets",
                        eng(vents.power, "W")
                    ),
                    short: format!("{was}{} to the room", eng(vents.power, "W")),
                    estimate: true,
                    state: "fine",
                    rise: None,
                },
                None => Away {
                    what: "vents",
                    name: "none".to_owned(),
                    text: "the box has no vents: all of it leaves through the walls".to_owned(),
                    short: "all of it leaves through the walls".to_owned(),
                    estimate: false,
                    state: "fine",
                    rise: None,
                },
            });
        } else if let Some(why) = &thermal.no_box {
            away.push(Away {
                what: "box",
                name: "not found".to_owned(),
                text: why.clone(),
                short: why.clone(),
                estimate: false,
                state: "unknown",
                rise: None,
            });
        }
    }

    let said = |from: f64, to: Option<f64>| match to {
        Some(to) if from == 0.0 => format!("under {}", percent(to)),
        Some(to) => format!("{:.0}–{}", from * 100.0, percent(to)),
        None => format!("over {}", percent(from)),
    };
    let steps = COLOURS
        .iter()
        .enumerate()
        .map(|(order, colour)| Step {
            colour,
            said: said(
                if order == 0 { 0.0 } else { BANDS[order - 1] },
                BANDS.get(order).copied(),
            ),
        })
        .collect();
    let signs = vec![
        Sign {
            state: "warm",
            sign: "△",
            word: "near",
            said: format!(
                "a junction within {:.0} K of its limit, or a part with a power rating that \
                 dissipates more than half of it",
                crate::heat::HEADROOM
            ),
        },
        Sign {
            state: "over",
            sign: "▲",
            word: "over",
            said: "hotter than its limit, or dissipating more than it may".to_owned(),
        },
        Sign {
            state: "unknown",
            sign: "?",
            word: "no rating",
            said: "no part is chosen for it, or the part's record does not say: its watts only"
                .to_owned(),
        },
    ];
    let verdict = verdict(heat, thermal, &shares, unrated, &away, stale);
    Marks {
        verdict,
        parts,
        away,
        scale: "the share of what each part may dissipate as it is mounted",
        steps,
        signs,
        conditions: conditions(circuit, heat, kept),
        quiet,
        quiet_said: (quiet > 0).then(|| {
            format!(
                "{quiet} part{} under {} of what {} may take {} not marked",
                if quiet == 1 { "" } else { "s" },
                percent(QUIET),
                if quiet == 1 { "it" } else { "they" },
                if quiet == 1 { "is" } else { "are" },
            )
        }),
        stale,
    }
}

impl Marks {
    pub fn of(&self, reference: &str) -> Option<&Mark> {
        self.parts.iter().find(|mark| mark.reference == reference)
    }

    /// The marks in words, a line each, for where a part has two
    /// judgements (in room air, and as it is mounted): the one a drawing
    /// shows, and which it is. Nothing where no part has two.
    pub fn text(&self) -> String {
        let two: Vec<&Mark> = self
            .parts
            .iter()
            .filter(|mark| mark.lines.iter().any(|line| line.starts_with("judged ")))
            .collect();
        if two.is_empty() {
            return String::new();
        }
        let mut text =
            "as marked on the drawings, the worse for each part of in room air and as mounted:\n"
                .to_owned();
        for mark in two {
            let _ = write!(
                text,
                "{:<8}{} {}",
                mark.state,
                mark.reference,
                eng(mark.power, "W")
            );
            if let (Some(share), Some(allowed)) = (mark.share, mark.allowed) {
                let _ = write!(text, ", {} of {}", percent(share), eng(allowed, "W"));
            }
            let _ = writeln!(text, ", judged {}", mark.judged);
        }
        text
    }
}

impl Mark {
    /// The classes of its pieces: `heat`, the drawing it is in, its
    /// step, its state, and `stale` where it is of a circuit that has
    /// changed.
    pub fn classes(&self, drawing: &str, stale: bool) -> String {
        let mut classes = match self.band {
            Some(band) => format!("heat {drawing} b{band} {}", self.state),
            None => format!("heat {drawing} {}", self.state),
        };
        if stale {
            classes.push_str(" stale");
        }
        classes
    }
}

/// How the marks are styled in one drawing (`sch`, `pcb`, `box`), whose
/// lines are so wide in its own measure: under `.heat`, hidden until
/// the heat is asked for. A step's colour is the piece's own colour, and
/// its outline and its plate take it; what is stale has no step's
/// colour. The colours are [`COLOURS`], which a test holds it to.
macro_rules! heat_style {
    ($drawing:literal, thin $thin:literal, thick $thick:literal, hair $hair:literal,
     dashes $dashes:literal, stale $stale:literal) => {
        concat!(
            ".heat.",
            $drawing,
            "{display:none;color:var(--faint,#8b97a5)}",
            ".heat.",
            $drawing,
            " .edge{fill:none;stroke:currentColor;stroke-width:",
            $thin,
            ";pointer-events:stroke}",
            ".heat.",
            $drawing,
            ".warm .edge,.heat.",
            $drawing,
            ".over .edge{stroke-width:",
            $thick,
            "}",
            ".heat.",
            $drawing,
            ".unknown .edge{stroke-dasharray:",
            $dashes,
            "}",
            ".heat.",
            $drawing,
            " .full{display:none}",
            ".heat.",
            $drawing,
            ".warm .full,.heat.",
            $drawing,
            ".over .full,.heat.",
            $drawing,
            ".unknown .full,.heat.",
            $drawing,
            ":hover .full,.heat.",
            $drawing,
            ".picked .full{display:inline}",
            ".heat.",
            $drawing,
            ":hover .brief,.heat.",
            $drawing,
            ".picked .brief{display:none}",
            ".heat.",
            $drawing,
            " .lead{stroke-width:",
            $hair,
            ";pointer-events:none}",
            ".heat.",
            $drawing,
            " .plate{fill:var(--paper,#11151a);fill-opacity:0.92;",
            "stroke:currentColor;stroke-width:",
            $hair,
            "}",
            ".heat.",
            $drawing,
            " .bar,.heat.",
            $drawing,
            " .swatch{fill:currentColor;stroke:none}",
            ".heat.",
            $drawing,
            " .tag text{font-family:ui-monospace,Menlo,Consolas,",
            "'DejaVu Sans Mono','Liberation Mono',monospace;fill:var(--ink,#e6ebf0);",
            "stroke:none;text-anchor:start}",
            ".heat.",
            $drawing,
            " .tag .watts{font-weight:700;fill:currentColor}",
            ".heat.",
            $drawing,
            ".b0{color:var(--heat-0,#5f8fc0)}",
            ".heat.",
            $drawing,
            ".b1{color:var(--heat-1,#3fae96)}",
            ".heat.",
            $drawing,
            ".b2{color:var(--heat-2,#d1a41a)}",
            ".heat.",
            $drawing,
            ".b3{color:var(--heat-3,#ec7a26)}",
            ".heat.",
            $drawing,
            ".b4{color:var(--heat-4,#f0483e)}",
            ".heat.",
            $drawing,
            ".legend{color:var(--line,#303843)}",
            ".heat.",
            $drawing,
            ".stale{color:var(--faint,#8b97a5)}",
            ".heat.",
            $drawing,
            ".stale .edge,.heat.",
            $drawing,
            ".stale .plate{stroke-dasharray:",
            $stale,
            "}",
            ".heat.",
            $drawing,
            ".stale .tag text{fill:var(--faint,#8b97a5)}"
        )
    };
}
pub(crate) use heat_style;

/// The marks' style over the schematic, in its steps.
pub const SCHEMATIC_STYLE: &str = heat_style!(
    "sch", thin "0.14", thick "0.28", hair "0.1", dashes "0.42 0.35", stale "0.2 0.28"
);

/// How large a tag of these lines is, in letters of `size`.
pub fn tag_size(lines: &[String], size: f64) -> [f64; 2] {
    let longest = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0) as f64;
    [
        longest * size * 0.6 + size * 1.3,
        lines.len() as f64 * size * 1.3 + size * 0.5,
    ]
}

/// A tag: a plate with a bar of the step's colour at its left and the
/// lines on it, its corner at `at`. The first line is the watts.
pub fn tag(lines: &[String], at: [f64; 2], size: f64) -> (String, [f64; 4]) {
    let [wide, tall] = tag_size(lines, size);
    let mut svg = format!(
        "<g class=\"tag\"><rect class=\"plate\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>\
         <rect class=\"bar\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
        n(at[0]),
        n(at[1]),
        n(wide),
        n(tall),
        n(at[0]),
        n(at[1]),
        n(size * 0.35),
        n(tall)
    );
    for (order, line) in lines.iter().enumerate() {
        let _ = write!(
            svg,
            "<text class=\"{}\" x=\"{}\" y=\"{}\" style=\"font-size:{}px\">{}</text>",
            if order == 0 { "watts" } else { "more" },
            n(at[0] + size * 0.8),
            n(at[1] + size * 1.15 + order as f64 * size * 1.3),
            n(size),
            esc(line)
        );
    }
    svg.push_str("</g>");
    (svg, [at[0], at[1], at[0] + wide, at[1] + tall])
}

/// A part's tags beside it, clear of `taken`, to which what is always
/// shown of them is added. A part that is near or over what it may
/// take, or has no rating, has its whole tag always. Any other has one
/// line (its watts and its share), and its whole tag in the same place
/// only for whoever points at it or picks it (`.full`, which the style
/// shows under `:hover` and `.picked`). Where the drawing has no room
/// for the line, a part under a quarter of what it may take has its
/// outline alone, and any other has its line where it covers least.
pub fn tags(
    mark: &Mark,
    about: [f64; 4],
    size: f64,
    gap: f64,
    taken: &mut Vec<[f64; 4]>,
) -> (String, [f64; 4]) {
    let whole = |at: [f64; 2], class: &str| {
        let (svg, bounds) = tag(&mark.lines, at, size);
        (svg.replacen("class=\"tag\"", class, 1), bounds)
    };
    if mark.state != "fine" {
        let (at, _) = beside(about, tag_size(&mark.lines, size), gap, taken);
        let (svg, bounds) = whole(at, "class=\"tag full\"");
        taken.push(bounds);
        let lead = lead(about, bounds, gap * 2.5).unwrap_or_default();
        return (format!("{lead}{svg}"), bounds);
    }
    let line = [mark.brief.clone()];
    let (at, on) = beside(about, tag_size(&line, size), gap, taken);
    let crowded = on > 0.0 && mark.band == Some(0);
    let mut svg = String::new();
    let mut shown = about;
    if !crowded {
        let (brief, bounds) = tag(&line, at, size);
        svg.push_str(&lead(about, bounds, gap * 2.5).unwrap_or_default());
        svg.push_str(&brief.replacen("class=\"tag\"", "class=\"tag brief\"", 1));
        taken.push(bounds);
        shown = bounds;
    }
    svg.push_str(&whole(at, "class=\"tag full\"").0);
    (svg, shown)
}

/// The outline about a part: one rectangle, and a second about it for a
/// part that is over, which no colour is needed to tell.
pub fn edge(mark: &Mark, [left, top, right, bottom]: [f64; 4], round: f64) -> String {
    let rect = |by: f64| {
        format!(
            "<rect class=\"edge\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\"/>",
            n(left - by),
            n(top - by),
            n(right - left + 2.0 * by),
            n(bottom - top + 2.0 * by),
            n(round + by)
        )
    };
    let mut svg = rect(0.0);
    if mark.state == "over" {
        svg.push_str(&rect(round));
    }
    svg
}

/// The legend of a picture file, its corner at `at`: the scale and its
/// signs, what the figures are for, and what takes heat away. A pane
/// says the same beside its drawing; a file has only itself.
pub fn legend(marks: &Marks, drawing: &str, at: [f64; 2], size: f64) -> crate::scene::Item {
    let mut lines: Vec<String> = Vec::new();
    if marks.stale {
        lines.push(
            "STALE: the circuit has changed since the run; every figure is what it was".to_owned(),
        );
    }
    lines.push(format!("HEAT  colour: {}", marks.scale));
    // The steps' line is drawn apart: a patch of each colour and its
    // words.
    let steps_at = lines.len();
    let steps: String = marks
        .steps
        .iter()
        .map(|step| format!("    {}  ", step.said))
        .collect();
    lines.push(steps);
    for sign in &marks.signs {
        lines.push(format!("{} {}: {}", sign.sign, sign.word, sign.said));
    }
    lines.push(
        "beside a part: its watts and that share; the whole tag where it is near, over or \
         without a rating; under 25 %, the outline alone where there is no room"
            .to_owned(),
    );
    lines.push(format!("for: {}", marks.conditions.join(" · ")));
    lines.extend(marks.quiet_said.clone());
    for away in &marks.away {
        lines.push(format!(
            "{} {}: {}{}",
            away.what,
            away.name,
            away.text,
            if away.estimate {
                " (an estimate of ours)"
            } else {
                ""
            }
        ));
    }
    let [wide, tall] = tag_size(&lines, size);
    let row = |order: usize| at[1] + size * 1.15 + order as f64 * size * 1.3;
    let mut svg = format!(
        "<g class=\"heat {drawing} legend\" data-key=\"heat:legend\"><g class=\"tag\">\
         <rect class=\"plate\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
        n(at[0]),
        n(at[1]),
        n(wide),
        n(tall)
    );
    for (order, line) in lines.iter().enumerate() {
        if order == steps_at {
            let mut x = at[0] + size * 0.8;
            for (step_order, step) in marks.steps.iter().enumerate() {
                let _ = write!(
                    svg,
                    "<g class=\"heat {drawing} b{step_order}\" style=\"display:inline\">\
                     <rect class=\"swatch\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></g>\
                     <text class=\"more\" x=\"{}\" y=\"{}\" style=\"font-size:{}px\">{}</text>",
                    n(x),
                    n(row(order) - size * 0.8),
                    n(size * 1.6),
                    n(size * 0.9),
                    n(x + size * 2.4),
                    n(row(order)),
                    n(size),
                    esc(&step.said)
                );
                x += (step.said.chars().count() as f64 + 6.0) * size * 0.6;
            }
            continue;
        }
        let _ = write!(
            svg,
            "<text class=\"more\" x=\"{}\" y=\"{}\" style=\"font-size:{}px\">{}</text>",
            n(at[0] + size * 0.8),
            n(row(order)),
            n(size),
            esc(line)
        );
    }
    svg.push_str("</g></g>");
    crate::scene::Item {
        key: "heat:legend".to_owned(),
        svg,
        bounds: [at[0], at[1], at[0] + wide, at[1] + tall],
    }
}

/// The room a picture file needs for its marks and their legend: `view`
/// grown to hold every piece of the heat in `items`, and the legend
/// under all of it.
pub fn in_view(
    marks: &Marks,
    drawing: &str,
    view: [f64; 4],
    items: &[&crate::scene::Item],
    size: f64,
) -> ([f64; 4], crate::scene::Item) {
    let mut all = view;
    for item in items.iter().filter(|item| item.key.starts_with("heat:")) {
        all = [
            all[0].min(item.bounds[0] - size),
            all[1].min(item.bounds[1] - size),
            all[2].max(item.bounds[2] + size),
            all[3].max(item.bounds[3] + size),
        ];
    }
    let legend = legend(marks, drawing, [all[0] + size, all[3] + size], size);
    all[2] = all[2].max(legend.bounds[2] + size);
    all[3] = legend.bounds[3] + size;
    (all, legend)
}

/// A line from a tag to what it is of, where the two are apart by more
/// than `near`: between the nearest points of the two boxes.
pub fn lead(of: [f64; 4], tag: [f64; 4], near: f64) -> Option<String> {
    let nearest = |from: [f64; 4], to: [f64; 4]| {
        let middle = [(to[0] + to[2]) / 2.0, (to[1] + to[3]) / 2.0];
        [
            middle[0].clamp(from[0], from[2]),
            middle[1].clamp(from[1], from[3]),
        ]
    };
    let a = nearest(of, tag);
    let b = nearest(tag, [a[0], a[1], a[0], a[1]]);
    let apart = (a[0] - b[0]).hypot(a[1] - b[1]);
    (apart > near).then(|| {
        format!(
            "<line class=\"edge lead\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
            n(a[0]),
            n(a[1]),
            n(b[0]),
            n(b[1])
        )
    })
}

/// Where a tag of this size goes about a box: to its right, under it,
/// over it or to its left, near and then further off, at the first place
/// that lies on nothing of `taken`; and where there is none, at the one
/// that lies on the least. With the place, how much of `taken` it lies
/// on there: nothing where the drawing had room.
pub fn beside(
    [left, top, right, bottom]: [f64; 4],
    [wide, tall]: [f64; 2],
    gap: f64,
    taken: &[[f64; 4]],
) -> ([f64; 2], f64) {
    let middle = (left + right) / 2.0 - wide / 2.0;
    let level = (top + bottom) / 2.0 - tall / 2.0;
    let mut places = Vec::new();
    for far in [1.0, 4.0, 8.0] {
        let off = gap * far;
        places.extend([
            [right + off, level],
            [middle, bottom + off],
            [middle, top - off - tall],
            [left - off - wide, level],
            [left, bottom + off],
            [right - wide, bottom + off],
            [left, top - off - tall],
            [right - wide, top - off - tall],
            [right + off, bottom + off],
            [left - off - wide, bottom + off],
            [right + off, top - off - tall],
            [left - off - wide, top - off - tall],
        ]);
    }
    // Then anywhere about it, the nearest first: a tag further off has
    // a line to its part.
    let centre = [(left + right) / 2.0, (top + bottom) / 2.0];
    let reach = 6.0 * tall.max(gap * 4.0) + (bottom - top) / 2.0;
    // In steps fine enough that a place between two things is found.
    let step = gap.max(tall / 4.0);
    let (across, down) = (step, step);
    let mut about: Vec<([f64; 2], f64)> = Vec::new();
    let columns = ((reach + wide) / across).ceil() as i32;
    let rows = (reach / down).ceil() as i32;
    for row in -rows..=rows {
        for column in -columns..=columns {
            let at = [
                centre[0] - wide / 2.0 + f64::from(column) * across,
                centre[1] - tall / 2.0 + f64::from(row) * down,
            ];
            // Not on the part itself.
            let clear = at[0] >= right + gap
                || at[0] + wide <= left - gap
                || at[1] >= bottom + gap
                || at[1] + tall <= top - gap;
            if clear {
                let far = (at[0] + wide / 2.0 - centre[0]).hypot(at[1] + tall / 2.0 - centre[1]);
                about.push((at, far));
            }
        }
    }
    about.sort_by(|a, b| a.1.total_cmp(&b.1));
    places.extend(about.into_iter().map(|(at, _)| at));
    let on = |at: &[f64; 2]| -> f64 {
        taken
            .iter()
            .map(|[l, t, r, b]| {
                let across = (at[0] + wide).min(*r) - at[0].max(*l);
                let down = (at[1] + tall).min(*b) - at[1].max(*t);
                if across > 0.0 && down > 0.0 {
                    across * down
                } else {
                    0.0
                }
            })
            .sum()
    };
    let mut best = (places[0], f64::MAX);
    for place in &places {
        let lies = on(place);
        if lies == 0.0 {
            return (*place, 0.0);
        }
        if lies < best.1 {
            best = (*place, lies);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_is_in_one_step_and_the_steps_are_said_in_order() {
        assert_eq!(band(0.0), 0);
        assert_eq!(band(0.25), 0);
        assert_eq!(band(0.26), 1);
        assert_eq!(band(0.5), 1);
        assert_eq!(band(0.75), 2);
        assert_eq!(band(1.0), 3);
        assert_eq!(band(1.01), 4);
        assert_eq!(band(7.0), 4);
        assert_eq!(percent(0.854), "85 %");
    }

    #[test]
    fn the_style_has_the_colour_of_every_step() {
        for (order, colour) in COLOURS.iter().enumerate() {
            assert!(
                SCHEMATIC_STYLE.contains(&format!(
                    ".heat.sch.b{order}{{color:var(--heat-{order},{colour})}}"
                )),
                "{colour}"
            );
            // The stylesheet's token is the same colour, and a white
            // sheet gets its own.
            let sheet = include_str!("../../../web/style.css");
            assert!(sheet.contains(&format!("\n  --heat-{order}: {colour};")));
            let on_paper = crate::scene::style_in(SCHEMATIC_STYLE, &crate::scene::PAPER);
            assert!(
                on_paper.contains(&format!(".heat.sch.b{order}{{color:{}}}", ON_PAPER[order])),
                "{on_paper}"
            );
            let dark = crate::scene::style_in(SCHEMATIC_STYLE, &crate::scene::DARK);
            assert!(dark.contains(&format!(".heat.sch.b{order}{{color:{colour}}}")));
        }
    }

    #[test]
    fn a_tag_is_as_large_as_its_lines() {
        let lines = vec![
            "△ near 1.70 W · 85 % of 2.00 W".to_owned(),
            "131 °C".to_owned(),
        ];
        let (svg, bounds) = tag(&lines, [10.0, 20.0], 1.0);
        assert_eq!([bounds[0], bounds[1]], [10.0, 20.0]);
        assert!(bounds[2] - bounds[0] > 30.0 * 0.6);
        assert_eq!(svg.matches("<text").count(), 2);
        assert!(svg.contains("class=\"watts\""), "{svg}");
    }

    fn mark(state: &'static str, share: f64) -> Mark {
        Mark {
            reference: "R1".to_owned(),
            power: share,
            allowed: Some(1.0),
            share: Some(share),
            band: Some(band(share)),
            temperature: None,
            limit: None,
            sink: None,
            state,
            judged: "in room air",
            brief: format!("{} · {}", eng(share, "W"), percent(share)),
            lines: vec![format!(
                "{} · {} of 1.00 W",
                eng(share, "W"),
                percent(share)
            )],
            text: String::new(),
        }
    }

    #[test]
    fn a_part_has_one_line_where_there_is_room_and_its_whole_tag_when_it_matters() {
        let about = [0.0, 0.0, 4.0, 2.0];
        // Room: one line beside it, on nothing, and the whole tag kept
        // for whoever asks.
        let mut taken = vec![[-50.0, 3.0, 50.0, 50.0]];
        let (svg, bounds) = tags(&mark("fine", 0.4), about, 1.0, 0.4, &mut taken);
        assert_eq!(svg.matches("class=\"tag brief\"").count(), 1, "{svg}");
        assert_eq!(svg.matches("class=\"tag full\"").count(), 1, "{svg}");
        assert!(svg.contains(">400 mW · 40 %</text>"), "{svg}");
        assert!(bounds[3] <= 3.0 || bounds[0] >= 50.0 || bounds[2] <= -50.0);
        assert_eq!(taken.len(), 2, "the line is in the next one's way");
        // No room anywhere: a part under a quarter of what it may take
        // has its outline alone, and takes nobody's place.
        let full = vec![[-500.0, -500.0, 500.0, 500.0]];
        let mut taken = full.clone();
        let (svg, bounds) = tags(&mark("fine", 0.1), about, 1.0, 0.4, &mut taken);
        assert!(!svg.contains("tag brief"), "{svg}");
        assert!(svg.contains("class=\"tag full\""), "{svg}");
        assert_eq!((bounds, taken.len()), (about, 1));
        // One that takes more keeps its line, where it covers least.
        let mut taken = full.clone();
        let (svg, _) = tags(&mark("fine", 0.4), about, 1.0, 0.4, &mut taken);
        assert!(svg.contains("tag brief"), "{svg}");
        // Near, over or without a rating: the whole tag always, and no
        // line besides.
        for state in ["warm", "over", "unknown"] {
            let mut taken = full.clone();
            let (svg, bounds) = tags(&mark(state, 0.9), about, 1.0, 0.4, &mut taken);
            assert!(!svg.contains("tag brief"), "{state}: {svg}");
            assert!(svg.contains("class=\"tag full\""), "{state}: {svg}");
            assert_ne!(bounds, about);
            assert_eq!(taken.len(), 2);
        }
        // The style shows the whole tag for those, and for what is
        // pointed at or picked.
        for rule in [
            ".heat.sch .full{display:none}",
            ".heat.sch.warm .full,.heat.sch.over .full,.heat.sch.unknown .full,\
             .heat.sch:hover .full,.heat.sch.picked .full{display:inline}",
            ".heat.sch:hover .brief,.heat.sch.picked .brief{display:none}",
        ] {
            assert!(SCHEMATIC_STYLE.contains(rule), "{rule}");
        }
    }
}
