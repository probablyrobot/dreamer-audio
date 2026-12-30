//! Bringing a circuit in from somebody else's file. A reader (`spice`)
//! turns the file's text into parts on nets; what is common to every
//! reader is here: which nets are rails, where the circuit meets the
//! world, how it is cut into stages along the signal's way, and the
//! operations that make it. Nothing here does I/O, and nothing writes a
//! circuit: what comes out is a list of `CircuitOp`, for the one writer.

pub mod kicad;
pub mod ltspice;
pub mod spice;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::circuit::{CircuitOp, Setting, Termination, Unit, natural_order, parse_quantity};
use crate::symbol::{ROTATIONS, rotated, symbol_for};

/// What whoever brings a file in may say of it, where the file does not.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    /// What to call the circuit, where the file has no title.
    #[serde(default)]
    pub name: Option<String>,
    /// The net the signal comes in on, as the file names it.
    #[serde(default)]
    pub input: Option<String>,
    /// The net it goes out on.
    #[serde(default)]
    pub output: Option<String>,
    /// The net that is the ground, as the file names it, for a file
    /// whose own names do not say: a netlist's is node 0 whatever is
    /// said.
    #[serde(default)]
    pub ground: Option<String>,
    /// The kind of component each named model is a model of, for a model
    /// that neither the file nor the library settles: `TL072` is an
    /// `opamp`.
    #[serde(default)]
    pub kinds: BTreeMap<String, String>,
}

/// A model the file defines and the circuit uses.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Defined {
    pub name: String,
    /// The kind of component it is a model of.
    pub kind: String,
}

/// What was read from a file.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Read {
    /// What the circuit is called.
    pub name: String,
    /// The operations that make it, on an empty circuit.
    pub ops: Vec<CircuitOp>,
    /// The models the file defines that the circuit uses and the library
    /// has not, for the library.
    pub models: Vec<Defined>,
    /// The text of every model the file defines, as it is written there.
    pub definitions: String,
    /// The models that are named and are nowhere: to be found.
    pub needs: Vec<String>,
    /// How what was taken was taken, where that is not plain.
    pub notes: Vec<String>,
    /// What could not be taken, each with its reason.
    pub left: Vec<String>,
    /// What a thing of the file is called here, where the name changed.
    pub names: Vec<(String, String)>,
}

/// A component to be, before it has its stage.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Part {
    pub reference: String,
    pub kind: String,
    pub value: Option<String>,
    pub model: Option<String>,
    pub pins: BTreeMap<String, Option<String>>,
    /// The things of the file it was made of, by their names there.
    pub from: Vec<String>,
    /// Where the file has it, for a file that says: the place, the turn
    /// and whether it is mirrored.
    pub place: Option<([i32; 2], u16, bool)>,
}

/// A circuit as a reader found it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Draft {
    pub name: String,
    pub description: String,
    pub parts: Vec<Part>,
    /// A potentiometer's name and setting, by its reference.
    pub controls: Vec<(String, String, f64)>,
    /// Supplies: the port's name, its net and its voltage.
    pub supplies: Vec<(String, String, f64)>,
    /// The nets the file itself says are rails and gives no voltage: a
    /// power symbol whose name says none.
    pub rails: Vec<String>,
    pub input: Option<String>,
    pub output: Option<String>,
    pub ground: String,
    /// Where the file has a port, by the port's net, for a file that
    /// says.
    pub ports: BTreeMap<String, [i32; 2]>,
    /// The stages the file itself has, each with its parts: the sheets of
    /// a drawing of several.
    pub sheets: Vec<(String, Vec<usize>)>,
}

/// A number as a value is written in a circuit file: `4.7k`, `47u`,
/// `250.001k`. Six figures, which is more than a part is made to.
pub(crate) fn written(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return "0".to_owned();
    }
    const SCALES: [(f64, &str); 8] = [
        (1e9, "G"),
        (1e6, "M"),
        (1e3, "k"),
        (1.0, ""),
        (1e-3, "m"),
        (1e-6, "u"),
        (1e-9, "n"),
        (1e-12, "p"),
    ];
    let size = value.abs();
    let (scale, prefix) = SCALES
        .iter()
        .find(|(scale, _)| size >= *scale * 0.999_999_5)
        .unwrap_or(&SCALES[7]);
    let mantissa = value / scale;
    let whole = mantissa.abs().log10().floor() as i32;
    let decimals = (5 - whole).clamp(0, 9) as usize;
    let mut text = format!("{mantissa:.decimals$}");
    if text.contains('.') {
        text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    }
    format!("{text}{prefix}")
}

/// A net's name as a circuit here has it, of a name a file gives one.
pub(crate) fn net_name(given: &str) -> String {
    let mut name: String = given
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if name.bytes().all(|c| c.is_ascii_digit()) {
        name = format!("n{name}");
    }
    name
}

/// Where a part goes so that its pins are most nearly where a file has
/// them, and how it is turned and mirrored for that. `there` is where
/// the file has the pins of what the part was made of, on our grid, each
/// with its net. A part with no symbol of ours, or none of whose nets is
/// there, goes to the middle of them.
pub(crate) fn fitted(part: &Part, there: &[&([f64; 2], String)]) -> Option<([i32; 2], u16, bool)> {
    if there.is_empty() {
        return None;
    }
    let middle = |points: &[[f64; 2]]| -> [f64; 2] {
        let n = points.len().max(1) as f64;
        [
            points.iter().map(|p| p[0]).sum::<f64>() / n,
            points.iter().map(|p| p[1]).sum::<f64>() / n,
        ]
    };
    let everything: Vec<[f64; 2]> = there.iter().map(|anchor| anchor.0).collect();
    let plainly = || {
        let [x, y] = middle(&everything);
        Some(([x.round() as i32, y.round() as i32], 0, false))
    };
    let Some(symbol) = symbol_for(&part.kind) else {
        return plainly();
    };
    // Each pin of ours with where the file has its net at this part.
    let mut pairs: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for pin in &symbol.pins {
        let Some(Some(net)) = part.pins.get(pin.name) else {
            continue;
        };
        let at: Vec<[f64; 2]> = there
            .iter()
            .filter(|anchor| anchor.1 == *net)
            .map(|anchor| anchor.0)
            .collect();
        if !at.is_empty() {
            pairs.push(([f64::from(pin.x), f64::from(pin.y)], middle(&at)));
        }
    }
    if pairs.is_empty() {
        return plainly();
    }
    let theirs: Vec<[f64; 2]> = pairs.iter().map(|pair| pair.1).collect();
    let centre = middle(&theirs);
    let mut best: Option<(f64, [i32; 2], u16, bool)> = None;
    for mirror in [false, true] {
        for rot in ROTATIONS {
            let ours: Vec<[f64; 2]> = pairs
                .iter()
                .map(|pair| {
                    let [x, y] = pair.0;
                    rotated(if mirror { [-x, y] } else { [x, y] }, rot)
                })
                .collect();
            let own = middle(&ours);
            let alike: f64 = ours
                .iter()
                .zip(&theirs)
                .map(|(a, b)| {
                    (a[0] - own[0]) * (b[0] - centre[0]) + (a[1] - own[1]) * (b[1] - centre[1])
                })
                .sum();
            if best.is_none_or(|known| alike > known.0 + 1e-9) {
                let at = [
                    (centre[0] - own[0]).round() as i32,
                    (centre[1] - own[1]).round() as i32,
                ];
                best = Some((alike, at, rot, mirror));
            }
        }
    }
    best.map(|(_, at, rot, mirror)| (at, rot, mirror))
}

/// Names put together as a sentence has them: `a`, `a and b`, `a, b and c`.
pub(crate) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// The kinds that amplify: a stage is what is about one, or about a few
/// that are joined directly.
const ACTIVE: [&str; 10] = [
    "npn",
    "pnp",
    "jfet_n",
    "jfet_p",
    "mosfet_n",
    "mosfet_p",
    "opamp",
    "triode",
    "pentode",
    "rectifier_tube",
];
/// A capacitor of at least this much from a net to the ground holds it
/// still: fed from a supply through a resistor or a choke, it is a rail.
/// Ours, and said with every rail that is taken.
const HOLDS: f64 = 1e-6;
/// The lowest that is heard, in hertz. A smaller capacitor holds a net
/// still too where what feeds the net and it turn below this: a
/// reference of two large resistors and 100 nF. Ours, and said.
const LOWEST: f64 = 20.0;
/// The most a resistor is that stands for a capacitor's own loss.
const LOSS: f64 = 100.0;
/// A net with more pins than this joins too much to say that two devices
/// on it are one stage.
const FEW: usize = 8;
/// The most devices in one stage: a longer run of directly joined ones is
/// cut along the signal's way.
const MOST: usize = 12;

/// The nets that are rails though no supply is on them: each fed from a
/// supply or another rail through a resistor or an inductor, and held by
/// a capacitor to the ground. And the nets that are fed so and have a
/// capacitor to the ground that does not hold them, each with the
/// frequency it turns at: said, so that none is passed over silently.
fn rails(draft: &Draft) -> (BTreeSet<String>, Vec<(String, f64)>) {
    let farads = |part: &Part| {
        part.value
            .as_deref()
            .and_then(|value| parse_quantity(value, Unit::Farad))
            .unwrap_or(0.0)
    };
    let two = |part: &Part| -> Option<(String, String)> {
        let mut nets = part.pins.values().flatten();
        let (first, second) = (nets.next()?.clone(), nets.next()?.clone());
        nets.next().is_none().then_some((first, second))
    };
    // A capacitor holds a net from the ground itself, or through the
    // resistor that stands for its own loss: a node with nothing else on
    // it.
    let mut pins_on: BTreeMap<&str, usize> = BTreeMap::new();
    for net in draft
        .parts
        .iter()
        .flat_map(|part| part.pins.values().flatten())
    {
        *pins_on.entry(net).or_default() += 1;
    }
    let grounded = |net: &String| {
        *net == draft.ground
            || (pins_on.get(net.as_str()) == Some(&2)
                && draft.parts.iter().any(|part| {
                    part.kind == "resistor"
                        && part
                            .value
                            .as_deref()
                            .and_then(|value| parse_quantity(value, Unit::Ohm))
                            .is_some_and(|ohms| ohms <= LOSS)
                        && two(part).is_some_and(|(a, b)| {
                            (a == *net && b == draft.ground) || (b == *net && a == draft.ground)
                        })
                }))
    };
    let mut held = BTreeSet::new();
    // All the capacitance from a net to the ground, whatever its size.
    let mut to_ground: BTreeMap<String, f64> = BTreeMap::new();
    for part in &draft.parts {
        if part.kind.starts_with("capacitor")
            && let Some((a, b)) = two(part)
        {
            let net = if grounded(&a) {
                b
            } else if grounded(&b) {
                a
            } else {
                continue;
            };
            if farads(part) >= HOLDS {
                held.insert(net.clone());
            }
            *to_ground.entry(net).or_default() += farads(part);
        }
    }
    let amount = |part: &Part, unit: Unit| {
        part.value
            .as_deref()
            .and_then(|value| parse_quantity(value, unit))
            .unwrap_or(0.0)
    };
    // Where a net fed through `part` turns with the capacitance that is
    // on it: with every resistor from it to a rail or the ground beside
    // each other, or with a choke alone.
    let turns_at = |part: &Part, net: &String, rails: &BTreeSet<String>| -> Option<f64> {
        let farads = *to_ground.get(net).filter(|farads| **farads > 0.0)?;
        if part.kind == "inductor" {
            let henries = amount(part, Unit::Henry);
            return (henries > 0.0)
                .then(|| 1.0 / (std::f64::consts::TAU * (henries * farads).sqrt()));
        }
        let mut siemens = 0.0;
        for other in draft.parts.iter().filter(|other| other.kind == "resistor") {
            let Some((a, b)) = two(other) else { continue };
            let far = if a == *net {
                b
            } else if b == *net {
                a
            } else {
                continue;
            };
            if rails.contains(&far) || far == draft.ground {
                let ohms = amount(other, Unit::Ohm);
                if ohms <= 0.0 {
                    return None;
                }
                siemens += 1.0 / ohms;
            }
        }
        (siemens > 0.0).then(|| siemens / (std::f64::consts::TAU * farads))
    };
    let mut rails: BTreeSet<String> = draft.supplies.iter().map(|s| s.1.clone()).collect();
    rails.extend(draft.rails.iter().cloned());
    let supplies = rails.clone();
    loop {
        let mut more = Vec::new();
        for part in &draft.parts {
            if part.kind != "resistor" && part.kind != "inductor" {
                continue;
            }
            let Some((a, b)) = two(part) else { continue };
            for (from, to) in [(&a, &b), (&b, &a)] {
                if !rails.contains(from) || rails.contains(to) || *to == draft.ground {
                    continue;
                }
                // Held itself, or the node inside a choke and its own
                // resistance, with a held net beyond.
                let beyond = pins_on.get(to.as_str()) == Some(&2)
                    && draft.parts.iter().any(|other| {
                        !std::ptr::eq(other, part)
                            && (other.kind == "resistor" || other.kind == "inductor")
                            && two(other).is_some_and(|(c, d)| {
                                (c == *to && held.contains(&d)) || (d == *to && held.contains(&c))
                            })
                    });
                let lightly = turns_at(part, to, &rails).is_some_and(|hertz| hertz < LOWEST);
                if held.contains(to) || beyond || lightly {
                    more.push(to.clone());
                }
            }
        }
        if more.is_empty() {
            break;
        }
        rails.extend(more);
    }
    // What is fed as a rail is and has a capacitor to the ground, and is
    // not one.
    let mut passed: BTreeMap<String, f64> = BTreeMap::new();
    for part in &draft.parts {
        if part.kind != "resistor" && part.kind != "inductor" {
            continue;
        }
        let Some((a, b)) = two(part) else { continue };
        for (from, to) in [(&a, &b), (&b, &a)] {
            if rails.contains(from)
                && !rails.contains(to)
                && *to != draft.ground
                && let Some(hertz) = turns_at(part, to, &rails)
            {
                let known = passed.entry(to.clone()).or_insert(hertz);
                *known = known.min(hertz);
            }
        }
    }
    rails.retain(|net| !supplies.contains(net) && *net != draft.ground);
    (rails, passed.into_iter().collect())
}

/// The rule a capacitor holds a net by, as an answer says it. The
/// figures are `HOLDS` and `LOWEST`.
const RULE: &str = "a capacitor of 1 µF or more, or a smaller one that turns with what feeds the \
                    net below 20 Hz: the rule is ours";

/// A figure to so many digits.
fn round_to(value: f64, figures: i32) -> f64 {
    if value == 0.0 || !value.is_finite() {
        return value;
    }
    let scale = 10_f64.powi(figures - 1 - value.abs().log10().floor() as i32);
    (value * scale).round() / scale
}

/// The nodes between a capacitor on a rail and the resistor that stands
/// for its loss: they carry no signal either.
fn between(draft: &Draft, quiet: &BTreeSet<String>) -> BTreeSet<String> {
    let mut pins_on: BTreeMap<&str, Vec<&Part>> = BTreeMap::new();
    for part in &draft.parts {
        for net in part.pins.values().flatten() {
            pins_on.entry(net).or_default().push(part);
        }
    }
    pins_on
        .into_iter()
        .filter(|(net, parts)| {
            !quiet.contains(*net)
                && parts.len() == 2
                && parts.iter().any(|part| part.kind.starts_with("capacitor"))
                && parts.iter().any(|part| part.kind == "resistor")
                && parts.iter().all(|part| {
                    part.pins
                        .values()
                        .flatten()
                        .all(|other| other == net || quiet.contains(other))
                })
        })
        .map(|(net, _)| net.to_owned())
        .collect()
}

/// A stage to be: its id, its name, and which parts are in it.
struct Cut {
    id: String,
    name: String,
    parts: Vec<usize>,
}

/// Cuts the parts into stages along the signal's way from the input:
/// each stage is about a device that amplifies, or a few joined directly,
/// with the passive parts nearest to it; what is only on rails and the
/// ground is the supply.
fn stages(draft: &Draft, quiet: &BTreeSet<String>) -> Vec<Cut> {
    let parts = &draft.parts;
    let signal = |part: &Part| -> Vec<String> {
        let mut nets: Vec<String> = part
            .pins
            .values()
            .flatten()
            .filter(|net| !quiet.contains(*net))
            .cloned()
            .collect();
        nets.sort();
        nets.dedup();
        nets
    };
    let nets_of: Vec<Vec<String>> = parts.iter().map(signal).collect();
    let mut on: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, nets) in nets_of.iter().enumerate() {
        for net in nets {
            on.entry(net).or_default().push(index);
        }
    }
    let is_active = |index: usize| ACTIVE.contains(&parts[index].kind.as_str());
    let supply: Vec<usize> = (0..parts.len())
        .filter(|index| nets_of[*index].is_empty() || parts[*index].kind == "rectifier_tube")
        .collect();
    let in_supply: BTreeSet<usize> = supply.iter().copied().collect();

    // How far each net is from the input, in parts gone through.
    let start = draft
        .input
        .clone()
        .filter(|net| on.contains_key(net.as_str()))
        .or_else(|| nets_of.iter().flatten().next().cloned());
    let mut far: BTreeMap<String, usize> = BTreeMap::new();
    let mut queue = VecDeque::new();
    if let Some(start) = start {
        far.insert(start.clone(), 0);
        queue.push_back(start);
    }
    while let Some(net) = queue.pop_front() {
        let here = far[&net];
        for index in on.get(net.as_str()).into_iter().flatten() {
            for next in &nets_of[*index] {
                if !far.contains_key(next) {
                    far.insert(next.clone(), here + 1);
                    queue.push_back(next.clone());
                }
            }
        }
    }
    let far_of = |index: usize| {
        nets_of[index]
            .iter()
            .map(|net| far.get(net).copied().unwrap_or(usize::MAX))
            .min()
            .unwrap_or(usize::MAX)
    };

    // The devices, in the order the signal meets them.
    let mut devices: Vec<usize> = (0..parts.len())
        .filter(|index| is_active(*index) && !in_supply.contains(index))
        .collect();
    devices.sort_by(|a, b| {
        far_of(*a)
            .cmp(&far_of(*b))
            .then_with(|| natural_order(&parts[*a].reference, &parts[*b].reference))
    });
    // Two that share a net of few pins, or a transformer, are one group.
    let mut group: BTreeMap<usize, usize> = devices.iter().map(|index| (*index, *index)).collect();
    fn top(group: &BTreeMap<usize, usize>, mut index: usize) -> usize {
        while group[&index] != index {
            index = group[&index];
        }
        index
    }
    let join = |a: usize, b: usize, group: &mut BTreeMap<usize, usize>| {
        let (a, b) = (top(group, a), top(group, b));
        if a != b {
            group.insert(a.max(b), a.min(b));
        }
    };
    // Devices of one kind that share two nets are in parallel: one, as
    // far as a stage goes.
    let every_net =
        |index: usize| -> BTreeSet<&String> { parts[index].pins.values().flatten().collect() };
    let mut one: BTreeMap<usize, usize> = devices.iter().map(|index| (*index, *index)).collect();
    for (place, first) in devices.iter().enumerate() {
        for second in &devices[place + 1..] {
            if parts[*first].kind == parts[*second].kind
                && parts[*first].model == parts[*second].model
                && every_net(*first).intersection(&every_net(*second)).count() >= 2
                && nets_of[*first]
                    .iter()
                    .any(|net| nets_of[*second].contains(net))
            {
                join(*first, *second, &mut one);
                join(*first, *second, &mut group);
            }
        }
    }
    for members in on.values() {
        if members.len() > FEW {
            continue;
        }
        let here: Vec<usize> = members
            .iter()
            .copied()
            .filter(|i| group.contains_key(i))
            .collect();
        for pair in here.windows(2) {
            join(pair[0], pair[1], &mut group);
        }
    }
    for (index, part) in parts.iter().enumerate() {
        if part.kind != "transformer" {
            continue;
        }
        let beside: Vec<usize> = nets_of[index]
            .iter()
            .flat_map(|net| on[net.as_str()].iter().copied())
            .filter(|other| group.contains_key(other))
            .collect();
        for pair in beside.windows(2) {
            join(pair[0], pair[1], &mut group);
        }
    }
    let mut cuts: Vec<Vec<usize>> = Vec::new();
    // Where a group's devices are going, and how many that are not in
    // parallel with one already there it has taken.
    let mut where_is: BTreeMap<usize, (usize, BTreeSet<usize>)> = BTreeMap::new();
    for device in &devices {
        let head = top(&group, *device);
        let unit = top(&one, *device);
        let at = match where_is.get_mut(&head) {
            Some((at, units)) if units.contains(&unit) || units.len() < MOST => {
                units.insert(unit);
                *at
            }
            _ => {
                cuts.push(Vec::new());
                where_is.insert(head, (cuts.len() - 1, BTreeSet::from([unit])));
                cuts.len() - 1
            }
        };
        cuts[at].push(*device);
    }

    // Every other part goes with the nearest devices.
    let mut near: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut queue = VecDeque::new();
    for (at, devices) in cuts.iter().enumerate() {
        for device in devices {
            for net in &nets_of[*device] {
                if !near.contains_key(net) {
                    near.insert(net.clone(), (0, at));
                    queue.push_back(net.clone());
                }
            }
        }
    }
    while let Some(net) = queue.pop_front() {
        let (steps, at) = near[&net];
        for index in on.get(net.as_str()).into_iter().flatten() {
            if is_active(*index) {
                continue;
            }
            for next in &nets_of[*index] {
                if !near.contains_key(next) {
                    near.insert(next.clone(), (steps + 1, at));
                    queue.push_back(next.clone());
                }
            }
        }
    }
    let devices_of = cuts.clone();
    if cuts.is_empty() {
        cuts.push(Vec::new());
    }
    for (index, nets) in nets_of.iter().enumerate() {
        if in_supply.contains(&index) || devices.contains(&index) {
            continue;
        }
        let at = nets
            .iter()
            .filter_map(|net| near.get(net))
            .min()
            .map_or(0, |(_, at)| *at);
        cuts[at].push(index);
    }
    // A device with next to nothing about it is no stage of its own: it
    // goes with the one before.
    let mut devices_of = devices_of;
    let mut at = 1;
    while at < cuts.len() {
        if cuts[at].len() < 3 {
            let few = cuts.remove(at);
            cuts[at - 1].extend(few);
            if at < devices_of.len() {
                let few = devices_of.remove(at);
                devices_of[at - 1].extend(few);
            }
        } else {
            at += 1;
        }
    }

    let mut made: Vec<Cut> = cuts
        .into_iter()
        .enumerate()
        .filter(|(_, parts)| !parts.is_empty())
        .map(|(at, members)| {
            let mut names: Vec<String> = devices_of
                .get(at)
                .into_iter()
                .flatten()
                .map(|index| parts[*index].reference.clone())
                .collect();
            names.sort_by(|a, b| natural_order(a, b));
            let name = match names.as_slice() {
                [] => "Circuit".to_owned(),
                [first, second, _, rest @ ..] if !rest.is_empty() => {
                    format!("About {first}, {second} and {} more", rest.len() + 1)
                }
                _ => format!("About {}", listed(&names)),
            };
            Cut {
                id: format!("stage-{}", at + 1),
                name,
                parts: members,
            }
        })
        .collect();
    if !supply.is_empty() {
        made.push(Cut {
            id: "supply".to_owned(),
            name: "Supply".to_owned(),
            parts: supply,
        });
    }
    made
}

/// The operations that make a draft on an empty circuit, with the notes
/// on what was decided for it.
pub(crate) fn ops_of(draft: &Draft, notes: &mut Vec<String>) -> Vec<CircuitOp> {
    let (rails, passed) = rails(draft);
    if !rails.is_empty() {
        let names: Vec<String> = rails.iter().cloned().collect();
        notes.push(format!(
            "{} {} taken as {} of the supply: fed from a supply through a resistor or a choke, and held \
             by a capacitor to the ground ({RULE})",
            listed(&names),
            if names.len() == 1 { "is" } else { "are" },
            if names.len() == 1 { "a rail" } else { "rails" },
        ));
    }
    for (net, hertz) in &passed {
        notes.push(format!(
            "{net} is fed from a supply through a resistor or a choke and has a capacitor to the \
             ground, and is not taken as a rail: they turn at {} Hz, which is heard ({RULE}); if \
             it is one all the same, give the net the class supply",
            written(round_to(*hertz, 2)),
        ));
    }
    let mut quiet: BTreeSet<String> = rails.clone();
    quiet.insert(draft.ground.clone());
    quiet.extend(draft.supplies.iter().map(|supply| supply.1.clone()));
    quiet.extend(draft.rails.iter().cloned());
    quiet.extend(between(draft, &quiet));
    // A file that says where its parts are is left as it was drawn: a
    // stage is a frame about its parts, and the frames of stages cut
    // along the signal's way would lie across a drawing made another way.
    let placed = draft.parts.iter().any(|part| part.place.is_some());
    let cuts = if !draft.sheets.is_empty() {
        notes.push(
            "the parts are where the file has them, on this grid, sheet beside sheet, and \
             the wires are drawn again; each sheet is a stage"
                .to_owned(),
        );
        draft
            .sheets
            .iter()
            .enumerate()
            .map(|(at, (name, parts))| Cut {
                id: format!("stage-{}", at + 1),
                name: name.clone(),
                parts: parts.clone(),
            })
            .collect()
    } else if placed {
        notes.push(
            "the parts are where the file has them, on this grid, and the wires are drawn \
             again; no stages are cut, since the file has none: make them as you come to know \
             the circuit"
                .to_owned(),
        );
        Vec::new()
    } else {
        stages(draft, &quiet)
    };
    let mut stage_of: BTreeMap<usize, &str> = BTreeMap::new();
    for cut in &cuts {
        for part in &cut.parts {
            stage_of.insert(*part, &cut.id);
        }
    }

    let mut ops = vec![CircuitOp::Describe {
        name: Some(draft.name.clone()),
        description: Some(draft.description.clone()),
    }];
    for cut in &cuts {
        ops.push(CircuitOp::AddStage {
            id: cut.id.clone(),
            name: cut.name.clone(),
            before: None,
        });
    }
    for (index, part) in draft.parts.iter().enumerate() {
        ops.push(CircuitOp::Add {
            reference: part.reference.clone(),
            kind: part.kind.clone(),
            value: part.value.clone(),
            model: part.model.clone(),
            part: None,
            pins: part.pins.clone(),
            stage: stage_of.get(&index).map(|id| (*id).to_owned()),
            at: part.place.map(|place| place.0),
            rot: part.place.map_or(0, |place| place.1),
            mirror: part.place.is_some_and(|place| place.2),
        });
    }
    // A file in which no ground was found has none here either, and
    // its reader has said so: it comes in, and the circuit's own checks
    // say what it lacks.
    let on = |net: &String| {
        draft
            .parts
            .iter()
            .any(|part| part.pins.values().flatten().any(|to| to == net))
    };
    if on(&draft.ground) {
        ops.push(CircuitOp::NetClass {
            net: draft.ground.clone(),
            class: "ground".to_owned(),
        });
    }
    let mut supplies: BTreeSet<&String> = rails.iter().collect();
    supplies.extend(draft.supplies.iter().map(|supply| &supply.1));
    supplies.extend(draft.rails.iter().filter(|net| on(net)));
    for net in supplies {
        ops.push(CircuitOp::NetClass {
            net: net.clone(),
            class: "supply".to_owned(),
        });
    }
    for (reference, name, setting) in &draft.controls {
        ops.push(CircuitOp::Control {
            reference: reference.clone(),
            name: Some(name.clone()),
            // A switch has positions and not a turn: it starts off.
            setting: Some(
                if draft
                    .parts
                    .iter()
                    .any(|part| part.reference == *reference && part.kind == "switch_spst")
                {
                    Setting::Position("off".to_owned())
                } else {
                    Setting::Rotation(*setting)
                },
            ),
        });
    }
    let port = |name: &str, kind: &str, net: &str| CircuitOp::AddPort {
        name: name.to_owned(),
        kind: kind.to_owned(),
        net: net.to_owned(),
        source: None,
        load: None,
        voltage: None,
        resistance: None,
        level: None,
        at: draft.ports.get(net).copied(),
        rot: 0,
    };
    // A port is called as no supply of the file is: a supply's port has
    // its net's name, and a file may call a rail `in` or `out`.
    let mut called: BTreeSet<String> = draft.supplies.iter().map(|s| s.0.clone()).collect();
    let mut free = |wanted: &str, what: &str, notes: &mut Vec<String>| -> String {
        let mut name = wanted.to_owned();
        let mut count = 1;
        while !called.insert(name.clone()) {
            count += 1;
            name = format!("{wanted}_{count}");
        }
        if name != wanted {
            notes.push(format!(
                "the {what}'s port is called {name}: a supply of the file is called {wanted}"
            ));
        }
        name
    };
    if let Some(net) = &draft.input {
        let name = free("in", "input", notes);
        let mut op = port(&name, "input", net);
        if let CircuitOp::AddPort { source, .. } = &mut op {
            *source = Some(Termination {
                kind: "ideal".to_owned(),
                resistance: None,
                inductance: None,
                capacitance: None,
                ..Termination::default()
            });
        }
        ops.push(op);
    }
    if let Some(net) = &draft.output {
        let name = free("out", "output", notes);
        let mut op = port(&name, "output", net);
        if let CircuitOp::AddPort { load, .. } = &mut op {
            *load = Some(Termination {
                kind: "resistive".to_owned(),
                resistance: Some("1G".to_owned()),
                inductance: None,
                capacitance: None,
                ..Termination::default()
            });
        }
        ops.push(op);
        ops.push(CircuitOp::AddProbe {
            name: "out".to_owned(),
            net: Some(net.clone()),
            minus: None,
            through: None,
            at: None,
        });
        notes.push(format!(
            "the output, on {net}, is given a load of 1 GΩ, which loads nothing: what the file \
             hangs on it is in the circuit, and what it drives is for you to say"
        ));
    }
    for (name, net, volts) in &draft.supplies {
        let mut op = port(name, "supply", net);
        if let CircuitOp::AddPort { voltage, .. } = &mut op {
            *voltage = Some(written(*volts));
        }
        ops.push(op);
    }
    if placed {
        ops.push(CircuitOp::Route { sheet: None });
    } else if !draft.parts.is_empty() {
        ops.push(CircuitOp::Tidy {
            stage: None,
            sheet: None,
        });
    }
    let said: Vec<String> = cuts
        .iter()
        .map(|cut| format!("{} ({})", cut.name, cut.parts.len()))
        .collect();
    if !said.is_empty() && !placed {
        notes.push(format!(
            "cut into {} along the signal's way{}: {}",
            if said.len() == 1 {
                "one stage".to_owned()
            } else {
                format!("{} stages", said.len())
            },
            draft
                .input
                .as_ref()
                .map_or(String::new(), |net| format!(" from {net}")),
            said.join(", ")
        ));
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_written_as_a_value_and_reads_back() {
        for (value, text) in [
            (4700.0, "4.7k"),
            (510e3, "510k"),
            (1e6, "1M"),
            (47e-6, "47u"),
            (20e-9, "20n"),
            (51e-12, "51p"),
            (250_001.0, "250.001k"),
            (9.0, "9"),
            (-46.0, "-46"),
            (0.4, "400m"),
            (75.3e-3, "75.3m"),
            (1e9, "1G"),
            (999.999_99, "1k"),
            (0.0, "0"),
        ] {
            assert_eq!(written(value), text);
        }
        for (value, unit) in [
            (4700.0, Unit::Ohm),
            (0.4, Unit::Ohm),
            (2.2e-9, Unit::Farad),
            (0.5e-12, Unit::Farad),
            (8.0, Unit::Henry),
            (-46.0, Unit::Volt),
            (123_456.0, Unit::Ohm),
        ] {
            let back = parse_quantity(&written(value), unit).unwrap();
            assert!(
                (back - value).abs() <= value.abs() * 1e-9,
                "{value}: {back}"
            );
        }
    }
}
