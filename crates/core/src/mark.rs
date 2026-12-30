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
    /// What its mark says, a line each.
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

/// The heat of a circuit as it is marked.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Marks {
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
        let mut share = part.share;
        if let (Some(there), Some(limit)) = (there.and_then(|there| there.temperature), limit)
            && limit > room
        {
            let by_rise = (there - room) / (limit - room);
            share = Some(share.map_or(by_rise, |share| share.max(by_rise)));
        }
        let mut state = part.state;
        if let Some(there) = there {
            state = worse(state, there.state);
        }
        // A share is of a rating: with none there is none.
        let allowed = share
            .filter(|share| *share > 0.0)
            .map(|share| part.power / share)
            .or(part.allowed);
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
    Marks {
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
/// that lies on the least.
pub fn beside(
    [left, top, right, bottom]: [f64; 4],
    [wide, tall]: [f64; 2],
    gap: f64,
    taken: &[[f64; 4]],
) -> [f64; 2] {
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
            return *place;
        }
        if lies < best.1 {
            best = (*place, lies);
        }
    }
    best.0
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
}
