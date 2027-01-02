//! What is wrong with a board file by itself, whatever its circuit is.
//!
//! These are things a file cannot mean: a part on no side, a track of no
//! width, a footprint nobody has. What the board has yet to do for its
//! circuit is not a problem but work, and is in `left.rs`.

use std::collections::BTreeSet;

use super::{Board, FORMAT, Key, LAYER_COUNTS, OffKey, Point, Problem, SIDES, shipped_named};
use crate::circuit::{is_name, split_reference};

/// Two metres either way: farther than any board goes.
const FARTHEST: i32 = 2_000_000;

fn near(point: Point) -> bool {
    point.iter().all(|value| value.abs() <= FARTHEST)
}

/// What is wrong with a closed shape, if anything.
fn shape_problem(points: &[Point]) -> Option<&'static str> {
    if points.len() < 3 {
        return Some("a shape has at least three corners");
    }
    if points.len() > 2000 {
        return Some("a shape has at most 2000 corners");
    }
    if !points.iter().all(|point| near(*point)) {
        return Some("a corner is more than two metres from the origin");
    }
    let closes = points.first() == points.last();
    if closes || points.windows(2).any(|pair| pair[0] == pair[1]) {
        return Some("two corners in a row are the same place; the last joins the first by itself");
    }
    None
}

impl Board {
    /// What is wrong with the file, if anything.
    pub fn problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        let mut report = |at: String, message: String| problems.push(Problem { at, message });
        if self.format != FORMAT {
            report(
                "format".to_owned(),
                format!(
                    "{} is not a format this reads; it reads {FORMAT}",
                    self.format
                ),
            );
        }
        if !LAYER_COUNTS.contains(&self.layers) {
            report(
                "layers".to_owned(),
                format!("a board has 2, 4 or 6 copper layers, not {}", self.layers),
            );
        }
        let layers = self.layer_names();
        if !self.outline.is_empty()
            && let Some(problem) = shape_problem(&self.outline)
        {
            report("outline".to_owned(), problem.to_owned());
        }

        if let Some(name) = &self.enclosure
            && super::enclosure_named(name).is_none_or(|known| known.name != name)
        {
            report(
                "enclosure".to_owned(),
                format!("there is no enclosure `{name}`: `daudio board enclosures` lists them"),
            );
        }
        if let Some(strips) = &self.strips {
            let on = |hole: &[u16; 2]| {
                (1..=strips.across).contains(&hole[0]) && (1..=strips.down).contains(&hole[1])
            };
            if !(2..=200).contains(&strips.across) || !(2..=200).contains(&strips.down) {
                report(
                    "strips".to_owned(),
                    "a stripboard is from 2 to 200 holes across and down".to_owned(),
                );
            }
            if !["across", "down"].contains(&strips.run.as_str()) {
                report(
                    "strips.run".to_owned(),
                    format!("strips run across or down, not `{}`", strips.run),
                );
            }
            for cut in &strips.cuts {
                if !on(cut) {
                    report(
                        "strips.cuts".to_owned(),
                        format!("the board has no hole {}", super::hole_said(*cut)),
                    );
                }
            }
            for link in &strips.links {
                if link.iter().any(|end| !on(end)) {
                    report(
                        "strips.links".to_owned(),
                        format!(
                            "the board has no hole for the link from {} to {}",
                            super::hole_said(link[0]),
                            super::hole_said(link[1])
                        ),
                    );
                } else if link[0] == link[1] {
                    report(
                        "strips.links".to_owned(),
                        format!(
                            "the link at {} goes from a hole to itself",
                            super::hole_said(link[0])
                        ),
                    );
                }
            }
            if !self.tracks.is_empty() || !self.vias.is_empty() || !self.zones.is_empty() {
                report(
                    "strips".to_owned(),
                    "a stripboard has no tracks, vias or pours".to_owned(),
                );
            }
            if self.outline != strips.outline() {
                report(
                    "outline".to_owned(),
                    "a stripboard's edge is its holes': half a pitch about them".to_owned(),
                );
            }
        }
        if let Some(name) = &self.rules.set
            && super::rule_set_named(name).is_none_or(|known| known.name != name)
        {
            report(
                "rules.set".to_owned(),
                format!("there is no rule set `{name}`: `daudio board rules` lists them"),
            );
        }
        for rule in &self.rules.also {
            if !super::OPTIONAL_RULES.contains(&rule.as_str()) {
                report(
                    "rules.also".to_owned(),
                    format!(
                        "`{rule}` is not a rule that can be asked for: there are {}",
                        super::OPTIONAL_RULES.join(" and ")
                    ),
                );
            }
        }
        let mut widths = BTreeSet::new();
        for width in &self.rules.widths {
            let of = match (&width.net, &width.class) {
                (Some(net), None) => format!("net {net}"),
                (None, Some(class)) if ["signal", "supply", "ground"].contains(&class.as_str()) => {
                    format!("class {class}")
                }
                (None, Some(class)) => {
                    report(
                        "rules.widths".to_owned(),
                        format!("a class is signal, supply or ground, not `{class}`"),
                    );
                    continue;
                }
                _ => {
                    report(
                        "rules.widths".to_owned(),
                        "a width is for a net or for a class, one of the two".to_owned(),
                    );
                    continue;
                }
            };
            if !(50..=20_000).contains(&width.width) {
                report(
                    "rules.widths".to_owned(),
                    format!("the width for {of} is from 0.05 to 20 mm"),
                );
            }
            if !widths.insert(of.clone()) {
                report(
                    "rules.widths".to_owned(),
                    format!("there are two widths for {of}"),
                );
            }
        }
        let mut said_of = BTreeSet::new();
        for known in &self.rules.volts {
            if known.net.is_empty() {
                report("rules.volts".to_owned(), "a voltage is a net's".to_owned());
            }
            match known.figure() {
                None => report(
                    "rules.volts".to_owned(),
                    format!(
                        "`{}` is not a voltage from -10 kV to 10 kV for {}",
                        known.volts, known.net
                    ),
                ),
                Some(figure) if known.ac && figure <= 0.0 => report(
                    "rules.volts".to_owned(),
                    format!(
                        "the alternating voltage of {} is its root mean square, more than \
                         nothing",
                        known.net
                    ),
                ),
                Some(_) => {}
            }
            if !said_of.insert(&known.net) {
                report(
                    "rules.volts".to_owned(),
                    format!("there are two voltages for {}", known.net),
                );
            }
        }
        if let Some(why) = self.rules.spacing.as_ref().and_then(super::Spacing::wrong) {
            report("rules.spacing".to_owned(), why);
        }
        let mut kept = BTreeSet::new();
        for keepout in &self.keepouts {
            let at = format!("keepouts.{}", keepout.name);
            if !is_name(&keepout.name) {
                report(at.clone(), format!("`{}` is not a name", keepout.name));
            }
            if !kept.insert(keepout.name.as_str()) {
                report(
                    at.clone(),
                    "there are two keep-outs of this name".to_owned(),
                );
            }
            let [l, t, r, b] = keepout.area;
            if l >= r || t >= b {
                report(
                    at.clone(),
                    "an area is left, top, right, bottom, with room between them".to_owned(),
                );
            }
            if !near([l, t]) || !near([r, b]) {
                report(
                    at.clone(),
                    "a corner is more than two metres from the origin".to_owned(),
                );
            }
            if keepout.why.len() > 200 || keepout.why.chars().any(char::is_control) {
                report(
                    at,
                    "what it is for is one line of at most 200 characters".to_owned(),
                );
            }
        }

        let mut names = BTreeSet::new();
        for footprint in &self.footprints {
            let at = format!("footprints.{}", footprint.name);
            for problem in footprint.problems() {
                report(at.clone(), problem);
            }
            if !names.insert(footprint.name.to_lowercase()) {
                report(
                    at.clone(),
                    "there are two footprints of this name".to_owned(),
                );
            }
            if let Some(shipped) = shipped_named(&footprint.name) {
                report(
                    at,
                    format!(
                        "{} comes with the app; a board's own footprint has a name of its own",
                        shipped.name
                    ),
                );
            }
        }

        let mut seen = BTreeSet::new();
        for (index, placed) in self.parts.iter().enumerate() {
            let Some(key) = placed.key() else {
                report(
                    format!("parts[{index}]"),
                    "say what it is with exactly one of `ref`, `port` and `pad`".to_owned(),
                );
                continue;
            };
            let at = key.to_string();
            match key {
                Key::Part(reference) => {
                    if !matches!(split_reference(reference), Some((_, None))) {
                        report(
                            at.clone(),
                            format!(
                                "`{reference}` is not a part's reference: letters and a number, \
                                 and no section's letter, since a case is placed whole"
                            ),
                        );
                    }
                }
                Key::Port(name) | Key::Pad(name) => {
                    if !is_name(name) {
                        report(at.clone(), format!("`{name}` is not a name"));
                    }
                }
            }
            match (key, &placed.net) {
                (Key::Pad(_), None) => {
                    report(at.clone(), "a pad for a wire says its `net`".to_owned());
                }
                (Key::Pad(_), Some(net)) if !is_name(net) => {
                    report(at.clone(), format!("`{net}` is not a net's name"));
                }
                (Key::Part(_) | Key::Port(_), Some(_)) => report(
                    at.clone(),
                    "its nets are the circuit's; only a pad for a wire says a `net`".to_owned(),
                ),
                _ => {}
            }
            if let Some(net) = &placed.metal
                && !is_name(net)
            {
                report(
                    format!("{at}.metal"),
                    format!("`{net}` is not a net's name"),
                );
            }
            if !seen.insert(at.clone()) {
                report(at.clone(), "it is on the board twice".to_owned());
            }
            if self.footprint(&placed.footprint).is_none() {
                report(
                    format!("{at}.footprint"),
                    format!(
                        "there is no footprint `{}`: `daudio board footprints` lists them",
                        placed.footprint
                    ),
                );
            }
            if !SIDES.contains(&placed.side.as_str()) {
                report(
                    format!("{at}.side"),
                    format!("`{}` is not a side; `front` or `back`", placed.side),
                );
            }
            if placed.rot >= 360 {
                report(
                    format!("{at}.rot"),
                    format!("{} degrees is more than a turn; 0 to 359", placed.rot),
                );
            }
            if placed.at.is_some_and(|point| !near(point)) {
                report(
                    format!("{at}.at"),
                    "it is more than two metres from the origin".to_owned(),
                );
            }
        }

        let mut away = BTreeSet::new();
        for (index, off) in self.off.iter().enumerate() {
            let Some(key) = off.key() else {
                report(
                    format!("off[{index}]"),
                    "say what is off the board with exactly one of `ref`, `port` and `net`"
                        .to_owned(),
                );
                continue;
            };
            let at = format!("off.{key}");
            match key {
                OffKey::Part(reference) => {
                    if !matches!(split_reference(reference), Some((_, None))) {
                        report(
                            at.clone(),
                            format!(
                                "`{reference}` is not a part's reference: letters and a number, \
                                 and no section's letter, since a case is off the board whole"
                            ),
                        );
                    }
                    if self.placed(Key::Part(reference)).is_some() {
                        report(
                            at.clone(),
                            "it is on the board too: a part is on the board or off it".to_owned(),
                        );
                    }
                }
                OffKey::Port(name) => {
                    if !is_name(name) {
                        report(at.clone(), format!("`{name}` is not a name"));
                    }
                    if self.placed(Key::Port(name)).is_some() {
                        report(
                            at.clone(),
                            "it is on the board too: a port is on the board or off it".to_owned(),
                        );
                    }
                }
                OffKey::Net(name) => {
                    if !is_name(name) {
                        report(at.clone(), format!("`{name}` is not a net's name"));
                    }
                    if !off.to.is_empty() {
                        report(
                            at.clone(),
                            "a net has no pins to say a pad for; `to` is a part's or a port's"
                                .to_owned(),
                        );
                    }
                }
            }
            if !away.insert(at.clone()) {
                report(at.clone(), "it is off the board twice".to_owned());
            }
            if off.place.len() > 80 || off.place.chars().any(char::is_control) {
                report(
                    at.clone(),
                    "where it is is one line of at most 80 characters".to_owned(),
                );
            }
            for (pin, pad) in &off.to {
                let plain = |text: &str| {
                    !text.is_empty() && text.len() <= 80 && !text.chars().any(char::is_control)
                };
                let pad_name = pad.strip_prefix("port:").unwrap_or(pad);
                if !plain(pin) || !is_name(pad_name) {
                    report(
                        at.clone(),
                        format!("`{pin}` to `{pad}` is not a pin and a pad's name"),
                    );
                }
            }
        }

        let layer_problem = |layer: &str| {
            (!layers.iter().any(|known| known == layer)).then(|| {
                format!(
                    "`{layer}` is not a layer of this board; it has {}",
                    layers.join(", ")
                )
            })
        };
        for (index, track) in self.tracks.iter().enumerate() {
            let at = format!("tracks[{index}]");
            if !is_name(&track.net) {
                report(at.clone(), format!("`{}` is not a net's name", track.net));
            }
            if let Some(problem) = layer_problem(&track.layer) {
                report(at.clone(), problem);
            }
            if track.width <= 0 || track.width > 20_000 {
                report(
                    at.clone(),
                    format!(
                        "a width of {} micrometres is not a track's; up to 20 mm",
                        track.width
                    ),
                );
            }
            if track.points.len() < 2 {
                report(
                    at.clone(),
                    "a track goes between at least two points".to_owned(),
                );
            } else if track.points.len() > 2000 {
                report(at.clone(), "a track has at most 2000 points".to_owned());
            }
            if track.points.windows(2).any(|pair| pair[0] == pair[1]) {
                report(
                    at.clone(),
                    "two points in a row are the same place".to_owned(),
                );
            }
            if !track.points.iter().all(|point| near(*point)) {
                report(
                    at,
                    "a point is more than two metres from the origin".to_owned(),
                );
            }
        }
        for (index, via) in self.vias.iter().enumerate() {
            let at = format!("vias[{index}]");
            if !is_name(&via.net) {
                report(at.clone(), format!("`{}` is not a net's name", via.net));
            }
            if via.drill <= 0 || via.size <= via.drill || via.size > 20_000 {
                report(
                    at.clone(),
                    format!(
                        "a hole of {} in copper of {} micrometres is not a via",
                        via.drill, via.size
                    ),
                );
            }
            if !near(via.at) {
                report(at, "it is more than two metres from the origin".to_owned());
            }
        }
        for (index, zone) in self.zones.iter().enumerate() {
            let at = format!("zones[{index}]");
            if !is_name(&zone.net) {
                report(at.clone(), format!("`{}` is not a net's name", zone.net));
            }
            if let Some(problem) = layer_problem(&zone.layer) {
                report(at.clone(), problem);
            }
            if let Some(problem) = shape_problem(&zone.outline) {
                report(at, problem.to_owned());
            }
        }
        for (index, hole) in self.holes.iter().enumerate() {
            if hole.drill <= 0 || hole.drill > 50_000 || !near(hole.at) {
                report(
                    format!("holes[{index}]"),
                    format!("a hole of {} micrometres there is not a hole", hole.drill),
                );
            }
            if !(0..=50_000).contains(&hole.clear) {
                report(
                    format!("holes[{index}]"),
                    "what is kept clear about a hole is from nothing to 50 mm".to_owned(),
                );
            }
            if self.holes[..index].iter().any(|other| other.at == hole.at) {
                report(
                    format!("holes[{index}]"),
                    "there are two holes at this place".to_owned(),
                );
            }
        }
        for (index, text) in self.texts.iter().enumerate() {
            let at = format!("texts[{index}]");
            if text.text.trim().is_empty() || text.text.len() > 200 {
                report(
                    at.clone(),
                    "it says nothing, or more than 200 letters".to_owned(),
                );
            }
            if text.text.chars().any(char::is_control) {
                report(at.clone(), "it is one line of plain letters".to_owned());
            }
            if !SIDES.contains(&text.side.as_str()) {
                report(
                    at.clone(),
                    format!("`{}` is not a side; `front` or `back`", text.side),
                );
            }
            if text.size <= 0 || text.size > 50_000 || text.rot >= 360 || !near(text.at) {
                report(at.clone(), "its size, turn or place is not one".to_owned());
            }
            if self.texts[..index]
                .iter()
                .any(|other| other.at == text.at && other.side == text.side)
            {
                report(
                    at,
                    "there are two texts at this place on this side".to_owned(),
                );
            }
        }
        problems
    }
}
