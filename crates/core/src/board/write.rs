//! Writing a board: always the same bytes for the same board.
//!
//! Keys come in a fixed order, what says nothing (the front, no turn) is
//! left out, and each thing is one line. Parts come first by reference,
//! then ports, then pads; copper is ordered by net, layer and place, so
//! two boards that are the same read the same whatever order they were
//! made in.

use serde_json::Value;

use super::{Board, Hole, Keepout, Key, Off, OffKey, Placed, Point, Text, Track, Via, Zone};
use crate::circuit::natural_order;

fn quoted(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

fn point(at: Point) -> String {
    format!("[{}, {}]", at[0], at[1])
}

fn points(all: &[Point]) -> String {
    let all: Vec<String> = all.iter().map(|at| point(*at)).collect();
    format!("[{}]", all.join(", "))
}

fn line(fields: Vec<Option<(&str, String)>>) -> String {
    let fields: Vec<String> = fields
        .into_iter()
        .flatten()
        .map(|(key, value)| format!("{}: {value}", quoted(key)))
        .collect();
    format!("{{{}}}", fields.join(", "))
}

fn side(side: &str) -> Option<(&'static str, String)> {
    (side != "front").then(|| ("side", quoted(side)))
}

fn rotation(rot: u16) -> Option<(&'static str, String)> {
    (rot != 0).then(|| ("rot", rot.to_string()))
}

fn placed(placed: &Placed) -> String {
    let named = |key: &'static str, value: &Option<String>| {
        value.as_ref().map(|value| (key, quoted(value)))
    };
    line(vec![
        named("ref", &placed.reference),
        named("port", &placed.port),
        named("pad", &placed.pad),
        named("net", &placed.net),
        Some(("footprint", quoted(&placed.footprint))),
        placed.at.map(|at| ("at", point(at))),
        side(&placed.side),
        rotation(placed.rot),
        placed.locked.then(|| ("locked", "true".to_owned())),
        named("metal", &placed.metal),
    ])
}

fn track(track: &Track) -> String {
    line(vec![
        Some(("net", quoted(&track.net))),
        Some(("layer", quoted(&track.layer))),
        Some(("width", track.width.to_string())),
        Some(("points", points(&track.points))),
    ])
}

fn via(via: &Via) -> String {
    line(vec![
        Some(("net", quoted(&via.net))),
        Some(("at", point(via.at))),
        Some(("drill", via.drill.to_string())),
        Some(("size", via.size.to_string())),
    ])
}

fn zone(zone: &Zone) -> String {
    line(vec![
        Some(("net", quoted(&zone.net))),
        Some(("layer", quoted(&zone.layer))),
        Some(("outline", points(&zone.outline))),
    ])
}

fn keepout(keepout: &Keepout) -> String {
    let [l, t, r, b] = keepout.area;
    line(vec![
        Some(("name", quoted(&keepout.name))),
        Some(("area", format!("[{l}, {t}, {r}, {b}]"))),
        (!keepout.why.is_empty()).then(|| ("why", quoted(&keepout.why))),
        keepout.no_pour.then(|| ("no_pour", "true".to_owned())),
    ])
}

fn off(off: &Off) -> String {
    let named = |key: &'static str, value: &Option<String>| {
        value.as_ref().map(|value| (key, quoted(value)))
    };
    let to: Vec<String> = off
        .to
        .iter()
        .map(|(pin, pad)| format!("{}: {}", quoted(pin), quoted(pad)))
        .collect();
    line(vec![
        named("ref", &off.reference),
        named("port", &off.port),
        named("net", &off.net),
        (!off.place.is_empty()).then(|| ("where", quoted(&off.place))),
        (!to.is_empty()).then(|| ("to", format!("{{{}}}", to.join(", ")))),
    ])
}

fn hole(hole: &Hole) -> String {
    line(vec![
        Some(("at", point(hole.at))),
        Some(("drill", hole.drill.to_string())),
        hole.plated.then(|| ("plated", "true".to_owned())),
        (hole.clear != 0).then(|| ("clear", hole.clear.to_string())),
    ])
}

fn text(text: &Text) -> String {
    line(vec![
        Some(("text", quoted(&text.text))),
        Some(("at", point(text.at))),
        side(&text.side),
        Some(("size", text.size.to_string())),
        rotation(text.rot),
    ])
}

fn section(name: &str, mut lines: Vec<String>, last: bool) -> String {
    let end = if last { "" } else { "," };
    if lines.is_empty() {
        return format!("  {}: []{end}\n", quoted(name));
    }
    for line in &mut lines {
        line.insert_str(0, "    ");
    }
    format!("  {}: [\n{}\n  ]{end}\n", quoted(name), lines.join(",\n"))
}

/// The order things on a board are written in.
fn order(a: &Placed, b: &Placed) -> std::cmp::Ordering {
    let rank = |placed: &Placed| match placed.key() {
        Some(Key::Part(_)) => 0,
        Some(Key::Port(_)) => 1,
        Some(Key::Pad(_)) => 2,
        None => 3,
    };
    let name = |placed: &Placed| {
        placed
            .reference
            .clone()
            .or_else(|| placed.port.clone())
            .or_else(|| placed.pad.clone())
            .unwrap_or_default()
    };
    rank(a)
        .cmp(&rank(b))
        .then_with(|| natural_order(&name(a), &name(b)))
}

impl Board {
    /// Puts everything in the order it is written in, so that two boards
    /// with the same things on them are equal.
    pub fn order(&mut self) {
        self.footprints
            .sort_by(|a, b| natural_order(&a.name, &b.name));
        self.keepouts
            .sort_by(|a, b| natural_order(&a.name, &b.name));
        if let Some(strips) = &mut self.strips {
            strips.cuts.sort_by_key(|cut| (cut[1], cut[0]));
            strips.cuts.dedup();
            for link in &mut strips.links {
                link.sort();
            }
            strips.links.sort();
            strips.links.dedup();
        }
        self.off.sort_by(|a, b| {
            let rank = |off: &Off| match off.key() {
                Some(OffKey::Part(_)) => 0,
                Some(OffKey::Port(_)) => 1,
                Some(OffKey::Net(_)) => 2,
                None => 3,
            };
            let name = |off: &Off| {
                off.reference
                    .clone()
                    .or_else(|| off.port.clone())
                    .or_else(|| off.net.clone())
                    .unwrap_or_default()
            };
            rank(a)
                .cmp(&rank(b))
                .then_with(|| natural_order(&name(a), &name(b)))
        });
        self.rules.also.sort();
        self.rules.also.dedup();
        // A net's own width before a class's, each by name.
        self.rules.widths.sort_by(|a, b| {
            (a.net.is_none(), &a.net, &a.class).cmp(&(b.net.is_none(), &b.net, &b.class))
        });
        self.rules
            .volts
            .sort_by(|a, b| natural_order(&a.net, &b.net));
        self.parts.sort_by(order);
        self.tracks.sort_by(|a, b| {
            natural_order(&a.net, &b.net)
                .then_with(|| a.layer.cmp(&b.layer))
                .then_with(|| a.points.cmp(&b.points))
                .then_with(|| a.width.cmp(&b.width))
        });
        self.vias.sort_by(|a, b| {
            natural_order(&a.net, &b.net)
                .then_with(|| a.at.cmp(&b.at))
                .then_with(|| (a.drill, a.size).cmp(&(b.drill, b.size)))
        });
        self.zones.sort_by(|a, b| {
            natural_order(&a.net, &b.net)
                .then_with(|| a.layer.cmp(&b.layer))
                .then_with(|| a.outline.cmp(&b.outline))
        });
        self.holes
            .sort_by_key(|hole| (hole.at, hole.drill, hole.plated, hole.clear));
        self.texts.sort_by(|a, b| {
            (a.at, &a.side, &a.text, a.size, a.rot).cmp(&(b.at, &b.side, &b.text, b.size, b.rot))
        });
    }

    /// The board as its file has it.
    pub fn to_json(&self) -> String {
        let mut ordered = self.clone();
        ordered.order();
        let Self {
            footprints,
            parts,
            tracks,
            vias,
            zones,
            holes,
            texts,
            ..
        } = &ordered;

        let mut out = String::from("{\n");
        out.push_str(&format!("  \"format\": {},\n", self.format));
        out.push_str(&format!("  \"layers\": {},\n", self.layers));
        out.push_str(&format!("  \"outline\": {},\n", points(&self.outline)));
        if let Some(enclosure) = &self.enclosure {
            out.push_str(&format!("  \"enclosure\": {},\n", quoted(enclosure)));
        }
        if !ordered.keepouts.is_empty() {
            out.push_str(&section(
                "keepouts",
                ordered.keepouts.iter().map(keepout).collect(),
                false,
            ));
        }
        if !ordered.off.is_empty() {
            out.push_str(&section(
                "off",
                ordered.off.iter().map(off).collect(),
                false,
            ));
        }
        if let Some(strips) = &ordered.strips {
            out.push_str(&format!(
                "  \"strips\": {},\n",
                serde_json::to_string(strips).expect("strips are plain data")
            ));
        }
        if !ordered.rules.is_usual() {
            out.push_str(&format!(
                "  \"rules\": {},\n",
                serde_json::to_string(&ordered.rules).expect("rules are plain data")
            ));
        }
        out.push_str(&section(
            "footprints",
            footprints
                .iter()
                .map(|footprint| {
                    // A footprint's own keys are in the order of its type.
                    serde_json::to_string(footprint).expect("a footprint is plain data")
                })
                .collect(),
            false,
        ));
        out.push_str(&section("parts", parts.iter().map(placed).collect(), false));
        out.push_str(&section(
            "tracks",
            tracks.iter().map(track).collect(),
            false,
        ));
        out.push_str(&section("vias", vias.iter().map(via).collect(), false));
        out.push_str(&section("zones", zones.iter().map(zone).collect(), false));
        out.push_str(&section("holes", holes.iter().map(hole).collect(), false));
        out.push_str(&section("texts", texts.iter().map(text).collect(), true));
        out.push_str("}\n");
        out
    }
}
