//! Laying out a whole circuit, or one stage of it, without anyone working
//! out coordinates: the stages in order, the signal from left to right
//! inside each, supplies above and ground below, and wires where they can
//! be drawn well.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::place::{Foot, feet};
use super::route::route;
use super::{Box4, NOTHING, join};
use crate::circuit::{Circuit, Component, natural_order};
use crate::symbol::symbol_for;

/// The room left between two stages, and between a stage and a port.
const BETWEEN: f64 = 8.0;
/// A net with more pins than this is a rail in all but name: it is named
/// at its pins, and does not say which component follows which.
const FEW: usize = 8;

fn class_of<'a>(circuit: &'a Circuit, net: &str) -> &'a str {
    circuit
        .nets
        .iter()
        .find(|line| line.name == net)
        .map_or("signal", |line| line.class.as_str())
}

/// How a component is turned, and where in its column it goes: 0 above
/// the signal (it hangs from a supply), 2 below (it stands on ground),
/// 1 in it.
fn turned(circuit: &Circuit, component: &Component) -> (u16, bool, u8) {
    let flat = symbol_for(&component.kind)
        .filter(|symbol| symbol.pins.len() == 2 && symbol.pins.iter().all(|pin| pin.y == 0));
    let Some(symbol) = flat else {
        return (0, false, 1);
    };
    let mut pins = symbol.pins.clone();
    pins.sort_by_key(|pin| pin.x);
    let class = |index: usize| {
        component
            .pins
            .get(pins[index].name)
            .and_then(Option::as_deref)
            .map_or("none", |net| class_of(circuit, net))
    };
    match (class(0), class(1)) {
        // Between a supply and ground: the supply is up.
        ("supply", "ground") => (270, false, 1),
        ("ground", "supply") => (90, false, 1),
        ("supply", "supply") | ("ground", "ground") => (0, false, 1),
        ("supply", _) => (270, false, 0),
        (_, "supply") => (90, false, 0),
        (_, "ground") => (270, false, 2),
        ("ground", _) => (90, false, 2),
        _ => (0, false, 1),
    }
}

/// One stage's components, placed relative to each other.
struct Laid {
    /// Reference, origin, rotation, mirror.
    placed: Vec<(String, [i32; 2], u16, bool)>,
    /// Everything they take, relative to the same origin.
    bounds: Box4,
}

/// Lays out the components of one stage (or those in none): columns in
/// the order the signal reaches them.
fn lay(
    circuit: &Circuit,
    members: &[&Component],
    feet: &BTreeMap<String, Foot>,
    poses: &BTreeMap<String, (u16, bool, u8)>,
) -> Laid {
    let inside: BTreeSet<&str> = members.iter().map(|c| c.reference.as_str()).collect();
    // The order of what is there: as placed, left to right, else by name.
    let mut order: Vec<&Component> = members.to_vec();
    if order.iter().all(|component| component.at.is_some()) {
        order.sort_by_key(|component| component.at.map(|at| (at[0], at[1])));
    } else {
        order.sort_by(|a, b| natural_order(&a.reference, &b.reference));
    }
    let index: BTreeMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(at, component)| (component.reference.as_str(), at))
        .collect();

    // Which nets carry the signal from one component to the next.
    let mut on: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut total: BTreeMap<&str, usize> = BTreeMap::new();
    let mut before: BTreeSet<&str> = BTreeSet::new();
    let first_stage = members
        .first()
        .and_then(|component| component.stage.as_deref());
    let stage_at = |stage: Option<&str>| {
        circuit
            .stages
            .iter()
            .position(|known| Some(known.id.as_str()) == stage)
            .unwrap_or(usize::MAX)
    };
    for component in &circuit.components {
        for net in component.pins.values().flatten() {
            if class_of(circuit, net) != "signal" {
                continue;
            }
            *total.entry(net).or_default() += 1;
            if inside.contains(component.reference.as_str()) {
                on.entry(net).or_default().push(&component.reference);
            } else if stage_at(component.stage.as_deref()) < stage_at(first_stage) {
                before.insert(net);
            }
        }
    }
    for port in circuit.ports.iter().filter(|port| port.kind == "input") {
        before.insert(&port.net);
    }
    on.retain(|net, _| total.get(net).is_some_and(|count| *count <= FEW));

    // Each component's column: how many components the signal passes to
    // reach it from where it enters the stage.
    let mut rank: BTreeMap<&str, usize> = BTreeMap::new();
    let mut queue: VecDeque<&str> = VecDeque::new();
    for component in &order {
        let enters = component
            .pins
            .values()
            .flatten()
            .any(|net| before.contains(net.as_str()) && on.contains_key(net.as_str()));
        if enters {
            rank.insert(&component.reference, 0);
            queue.push_back(&component.reference);
        }
    }
    let by_name: BTreeMap<&str, &Component> =
        order.iter().map(|c| (c.reference.as_str(), *c)).collect();
    loop {
        while let Some(reference) = queue.pop_front() {
            let here = rank[reference];
            for net in by_name[reference].pins.values().flatten() {
                for other in on.get(net.as_str()).into_iter().flatten() {
                    if !rank.contains_key(other) {
                        rank.insert(other, here + 1);
                        queue.push_back(other);
                    }
                }
            }
        }
        // What the signal does not reach starts again to the right.
        let Some(next) = order
            .iter()
            .find(|c| !rank.contains_key(c.reference.as_str()))
        else {
            break;
        };
        let after = rank.values().max().map_or(0, |last| last + 1);
        rank.insert(&next.reference, after);
        queue.push_back(&next.reference);
    }

    // Columns, none taller than the stage is meant to be.
    let tall = ((order.len() as f64).sqrt() * 1.3).round().clamp(3.0, 14.0) as usize;
    let last = rank.values().max().copied().unwrap_or(0);
    // Ranks side by side share a column while it has room, so that a
    // long chain folds instead of running off to the right.
    let mut columns: Vec<Vec<&Component>> = Vec::new();
    let mut open: Vec<&Component> = Vec::new();
    for column in 0..=last {
        let here: Vec<&Component> = order
            .iter()
            .filter(|component| rank[component.reference.as_str()] == column)
            .copied()
            .collect();
        if !open.is_empty() && open.len() + here.len() > tall {
            columns.push(std::mem::take(&mut open));
        }
        open.extend(here);
        while open.len() > tall {
            let rest = open.split_off(tall);
            columns.push(std::mem::replace(&mut open, rest));
        }
    }
    if !open.is_empty() {
        columns.push(open);
    }
    for column in &mut columns {
        column.sort_by_key(|component| {
            (
                poses[&component.reference].2,
                index[component.reference.as_str()],
            )
        });
    }

    // Each column: what hangs from a supply goes up from the line the
    // signal runs along, the rest down from it.
    let mut placed = Vec::new();
    let mut bounds = NOTHING;
    let mut left = 0.0_f64;
    for column in &columns {
        let foot = |component: &Component| &feet[&component.reference];
        let reach_left = column.iter().map(|c| -foot(c).all[0]).fold(0.0, f64::max);
        let reach_right = column.iter().map(|c| foot(c).all[2]).fold(0.0, f64::max);
        let x = (left + reach_left).ceil();
        let (above, below): (Vec<&&Component>, Vec<&&Component>) =
            column.iter().partition(|c| poses[&c.reference].2 == 0);
        let mut put = |component: &Component, y: f64| {
            let (rot, mirror, _) = poses[&component.reference];
            let at = [x as i32, y as i32];
            let [l, t, r, b] = foot(component).all;
            bounds = join(bounds, [x + l, y + t, x + r, y + b]);
            placed.push((component.reference.clone(), at, rot, mirror));
        };
        let mut edge = -1.0;
        for component in above.iter().rev() {
            let y = (edge - foot(component).all[3]).floor();
            put(component, y);
            edge = y + foot(component).all[1] - 1.0;
        }
        let mut edge = 0.0;
        for component in below {
            let y = (edge - foot(component).all[1]).ceil();
            put(component, y);
            edge = y + foot(component).all[3] + 1.0;
        }
        left = x + reach_right + 2.0;
    }
    Laid { placed, bounds }
}

fn count(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// Draws as wires the signal nets that have none and join few pins,
/// where that can be done well. Nothing is moved, and a net that is drawn
/// already stays as it is.
pub(crate) fn draw(circuit: &mut Circuit) -> Result<String, String> {
    let placed = |name: &str| {
        circuit
            .components
            .iter()
            .any(|component| component.reference == name && component.at.is_some())
    };
    let mut wanted = Vec::new();
    let mut named = 0;
    for net in circuit.used_nets() {
        if class_of(circuit, &net) != "signal" {
            continue;
        }
        let bare = circuit
            .nets
            .iter()
            .find(|line| line.name == net)
            .is_none_or(|line| line.wires.is_empty() && line.flags.is_empty());
        if !bare {
            continue;
        }
        let pins: Vec<&Component> = circuit
            .components
            .iter()
            .filter(|component| component.pins.values().flatten().any(|to| *to == net))
            .collect();
        let ends: usize = pins
            .iter()
            .map(|component| {
                component
                    .pins
                    .values()
                    .flatten()
                    .filter(|to| **to == net)
                    .count()
            })
            .sum();
        // A port that has its place is an end of its net like a pin. As
        // `tidy` does, a net that runs from one stage to another is named
        // at its pins and not drawn across the frames.
        let ports = circuit
            .ports
            .iter()
            .filter(|port| port.net == net && port.at.is_some())
            .count();
        let together = pins.windows(2).all(|pair| pair[0].stage == pair[1].stage);
        if together
            && (2..=FEW).contains(&(ends + ports))
            && pins.iter().all(|component| placed(&component.reference))
        {
            wanted.push(net);
        } else {
            named += 1;
        }
    }
    let asked = wanted.len();
    let drawn = route(circuit, &wanted);
    let left = named + asked - drawn.len();
    Ok(format!(
        "drew {} as wires; {} named at {} pins",
        count(drawn.len(), "net"),
        if left == 1 {
            "1 is".to_owned()
        } else {
            format!("{left} are")
        },
        if left == 1 { "its" } else { "their" },
    ))
}

/// Lays out the whole circuit, or with `stage` only that stage, where it
/// is. Positions, wires and flags it replaces are gone; nothing else of
/// the circuit changes.
pub(crate) fn tidy(circuit: &mut Circuit, stage: Option<&str>) -> Result<String, String> {
    // What is there is read from a copy, so that it can be changed below.
    let was = circuit.clone();
    let was = &was;
    if let Some(stage) = stage
        && !was.stages.iter().any(|known| known.id == stage)
    {
        return Err(format!("there is no stage \"{stage}\""));
    }
    let poses: BTreeMap<String, (u16, bool, u8)> = was
        .components
        .iter()
        .map(|component| (component.reference.clone(), turned(was, component)))
        .collect();
    let turns = poses
        .iter()
        .map(|(name, pose)| (name.clone(), (pose.0, pose.1)))
        .collect();
    let feet = feet(was, &turns);

    // The groups to lay out: each stage in order, then what is in none.
    let known = |component: &Component| {
        was.stages
            .iter()
            .any(|known| Some(&known.id) == component.stage.as_ref())
    };
    let mut groups: Vec<(Option<&str>, Vec<&Component>)> = was
        .stages
        .iter()
        .map(|known| {
            let members = was
                .components
                .iter()
                .filter(|component| component.stage.as_deref() == Some(&known.id))
                .collect();
            (Some(known.id.as_str()), members)
        })
        .collect();
    groups.push((None, was.components.iter().filter(|c| !known(c)).collect()));
    groups.retain(|(_, members)| !members.is_empty());
    if let Some(stage) = stage {
        groups.retain(|(id, _)| *id == Some(stage));
        if groups.is_empty() {
            return Err(format!(
                "the stage \"{stage}\" has no components to lay out"
            ));
        }
    }
    let laid: Vec<Laid> = groups
        .iter()
        .map(|(_, members)| lay(was, members, &feet, &poses))
        .collect();

    // Where each group goes.
    let mut origins: Vec<[f64; 2]> = Vec::new();
    let mut ports: Vec<(String, [i32; 2])> = Vec::new();
    if stage.is_some() {
        // One stage stays where it is: its top left corner does not move.
        // A stage not placed yet goes to the right of everything.
        let members = &groups[0].1;
        let mut old = NOTHING;
        let mut all = NOTHING;
        for component in &was.components {
            if let Some(at) = component.at {
                let [l, t, r, b] = feet[&component.reference].all;
                let here = [
                    f64::from(at[0]) + l,
                    f64::from(at[1]) + t,
                    f64::from(at[0]) + r,
                    f64::from(at[1]) + b,
                ];
                all = join(all, here);
                if members
                    .iter()
                    .any(|member| member.reference == component.reference)
                {
                    old = join(old, here);
                }
            }
        }
        let corner = if members.iter().all(|member| member.at.is_some()) {
            [old[0], old[1]]
        } else if all == NOTHING {
            [0.0, 0.0]
        } else {
            [all[2] + BETWEEN, all[1]]
        };
        origins.push([
            (corner[0] - laid[0].bounds[0]).round(),
            (corner[1] - laid[0].bounds[1]).round(),
        ]);
    } else {
        // All of them: in rows, as wide as makes the whole about twice as
        // wide as it is tall.
        let size = |laid: &Laid| {
            [
                laid.bounds[2] - laid.bounds[0],
                laid.bounds[3] - laid.bounds[1] + 6.0,
            ]
        };
        let area: f64 = laid
            .iter()
            .map(|laid| (size(laid)[0] + BETWEEN) * (size(laid)[1] + BETWEEN))
            .sum();
        let widest = laid.iter().map(|laid| size(laid)[0]).fold(0.0, f64::max);
        let row = (area * 2.2).sqrt().max(widest);
        let (mut x, mut y, mut tall) = (0.0, 0.0, 0.0_f64);
        let mut last = [0.0, 0.0, 0.0];
        for group in &laid {
            let [w, h] = size(group);
            if x > 0.0 && x + w > row {
                x = 0.0;
                y += tall + BETWEEN + 4.0;
                tall = 0.0;
            }
            origins.push([
                (x - group.bounds[0]).round(),
                (y + 6.0 - group.bounds[1]).round(),
            ]);
            last = [x + w, y + 6.0, y];
            x += w + BETWEEN;
            tall = tall.max(h);
        }
        // Inputs wait left of the first stage, outputs right of the last,
        // supplies above the first.
        let mut waiting = [0, 0, 0];
        for port in &was.ports {
            let room = BETWEEN + port.net.chars().count() as f64 * 0.6;
            let (slot, at) = match port.kind.as_str() {
                "supply" => (2, [6.0, -8.0]),
                "output" => (1, [last[0] + room + 2.0, last[1] + 4.0]),
                _ => (0, [-room - 2.0, 10.0]),
            };
            let nth = f64::from(waiting[slot]);
            waiting[slot] += 1;
            let at = if slot == 2 {
                [at[0] + nth * 14.0, at[1]]
            } else {
                [at[0], at[1] + nth * 8.0]
            };
            ports.push((
                port.name.clone(),
                [at[0].round() as i32, at[1].round() as i32],
            ));
        }
    }

    // Write the places, and take away the wires and flags that went with
    // the old ones.
    let moved: BTreeSet<String> = laid
        .iter()
        .flat_map(|laid| laid.placed.iter().map(|placed| placed.0.clone()))
        .collect();
    let mut touched: BTreeSet<String> = BTreeSet::new();
    for (group, origin) in laid.iter().zip(&origins) {
        for (reference, at, rot, mirror) in &group.placed {
            let component = circuit
                .components
                .iter_mut()
                .find(|component| component.reference == *reference)
                .expect("a component that was laid out");
            component.at = Some([at[0] + origin[0] as i32, at[1] + origin[1] as i32]);
            component.rot = *rot;
            component.mirror = *mirror;
            touched.extend(component.pins.values().flatten().cloned());
        }
    }
    for (name, at) in ports {
        if let Some(port) = circuit.ports.iter_mut().find(|port| port.name == name) {
            port.at = Some(at);
            port.rot = 0;
            touched.insert(port.net.clone());
        }
    }
    let mut unplaced = 0;
    for net in &mut circuit.nets {
        if stage.is_none() || touched.contains(&net.name) {
            net.wires.clear();
            net.flags.clear();
        }
    }
    for probe in &mut circuit.probes {
        // A probe was placed against what has now moved.
        let moves = stage.is_none()
            || probe.net.as_ref().is_some_and(|net| touched.contains(net))
            || probe
                .through
                .as_ref()
                .is_some_and(|through| moved.contains(through));
        if moves && probe.at.take().is_some() {
            unplaced += 1;
        }
    }

    // Wires for the nets that stay inside one group and join few pins.
    let mut wanted = Vec::new();
    for net in circuit.used_nets() {
        if class_of(circuit, &net) != "signal" || !(stage.is_none() || touched.contains(&net)) {
            continue;
        }
        let on_port = circuit.ports.iter().any(|port| port.net == net);
        let pins: Vec<&Component> = circuit
            .components
            .iter()
            .filter(|component| component.pins.values().flatten().any(|to| *to == net))
            .collect();
        let together = groups.iter().any(|(_, members)| {
            pins.iter().all(|pin| {
                members
                    .iter()
                    .any(|member| member.reference == pin.reference)
            })
        });
        let ends: usize = pins
            .iter()
            .map(|component| {
                component
                    .pins
                    .values()
                    .flatten()
                    .filter(|to| **to == net)
                    .count()
            })
            .sum();
        if together && !on_port && (2..=FEW).contains(&ends) {
            wanted.push(net);
        }
    }
    let drawn = route(circuit, &wanted);

    let mut said = format!(
        "laid out {} in {}; drew {} as wires",
        count(moved.len(), "component"),
        count(groups.len(), "stage"),
        count(drawn.len(), "net"),
    );
    if unplaced > 0 {
        said.push_str(&format!(
            "; {} lost {} place",
            count(unplaced, "probe"),
            if unplaced == 1 { "its" } else { "their" }
        ));
    }
    Ok(said)
}
