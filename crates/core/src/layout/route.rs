//! Drawing a net's wires: straight pieces, horizontal or vertical, from
//! pin to pin, around every symbol and label, never over or across
//! another net's wire, with as few bends as that allows. A net that
//! cannot be drawn so is left to its name at each pin.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet};

use super::grown;
use crate::circuit::Circuit;
use crate::scene::{Scene, ShapeKind};

type Cell = (i32, i32);
/// A pin's point and the way out of it, as an index into `WAYS`.
type End = (Cell, usize);

const WAYS: [Cell; 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
/// What a bend costs, in steps: a wire goes three steps further to
/// avoid one.
const BEND: u32 = 3;
/// How many places a search may look at before the net is left named.
const SEARCH: usize = 40_000;
/// What going across another net's wire costs, where that is allowed:
/// a wire goes a long way round first.
const ACROSS: u32 = 14;

/// The whole points a box covers once grown by `by`.
fn cells(bounds: [f64; 4], by: f64) -> impl Iterator<Item = Cell> {
    let [l, t, r, b] = grown(bounds, by);
    let (l, t, r, b) = (
        l.ceil() as i32,
        t.ceil() as i32,
        r.floor() as i32,
        b.floor() as i32,
    );
    (l..=r).flat_map(move |x| (t..=b).map(move |y| (x, y)))
}

/// The whole points a wire lies on or goes close by, of those inside
/// `within`: as many as that part of it is long, where its box would be
/// as many as it is long times as it is wide, and a wire may be as long
/// as a sheet is allowed to be wide. A level or an upright wire's are
/// its box's.
fn along([x1, y1, x2, y2]: [f64; 4], within: [f64; 4]) -> BTreeSet<Cell> {
    // The part of the wire inside, as the share of its length where it
    // comes in and where it goes out.
    // Nowhere to look, with no net to draw: nothing is in the way.
    if within[0] > within[2] || within[1] > within[3] {
        return BTreeSet::new();
    }
    let (mut enters, mut leaves) = (0.0_f64, 1.0_f64);
    for (from, by, least, most) in [
        (x1, x2 - x1, within[0], within[2]),
        (y1, y2 - y1, within[1], within[3]),
    ] {
        if by == 0.0 {
            if from < least || from > most {
                return BTreeSet::new();
            }
            continue;
        }
        let (a, b) = ((least - from) / by, (most - from) / by);
        enters = enters.max(a.min(b));
        leaves = leaves.min(a.max(b));
    }
    if enters > leaves {
        return BTreeSet::new();
    }
    let steps = (2.0 * (x2 - x1).abs().max((y2 - y1).abs())).ceil().max(1.0);
    let first = (enters * steps).floor() as u32;
    let last = (leaves * steps).ceil() as u32;
    (first..=last)
        .map(|step| {
            let part = f64::from(step) / steps;
            (
                (x1 + (x2 - x1) * part).round() as i32,
                (y1 + (y2 - y1) * part).round() as i32,
            )
        })
        .collect()
}

fn way_of(facing: [f64; 2]) -> usize {
    WAYS.iter()
        .position(|way| [f64::from(way.0), f64::from(way.1)] == facing)
        .unwrap_or(0)
}

/// The shortest way from `from`, leaving in the direction `way`, to any
/// of `to`, through cells that are not `taken`, inside `within`.
///
/// `across` says of a cell whether a wire lies in it that may be gone
/// across, and which way that wire runs (0 level, 1 upright): it is
/// gone across only straight and square to it.
fn find(
    from: Cell,
    way: usize,
    to: &HashSet<Cell>,
    taken: &dyn Fn(Cell) -> bool,
    across: &dyn Fn(Cell) -> Option<usize>,
    within: [i32; 4],
) -> Option<Vec<Cell>> {
    if to.contains(&from) {
        return Some(vec![from]);
    }
    let mut best: HashMap<(Cell, usize), u32> = HashMap::new();
    let mut came: HashMap<(Cell, usize), (Cell, usize)> = HashMap::new();
    let mut open = BinaryHeap::new();
    best.insert((from, way), 0);
    open.push(Reverse((0u32, from, way)));
    let mut looked = 0;
    while let Some(Reverse((cost, cell, way))) = open.pop() {
        if best.get(&(cell, way)).is_some_and(|known| *known < cost) {
            continue;
        }
        looked += 1;
        if looked > SEARCH {
            return None;
        }
        let on_wire = across(cell).is_some();
        for (next_way, step) in WAYS.iter().enumerate() {
            // Never straight back.
            if next_way == (way + 2) % 4 {
                continue;
            }
            // Across a wire there is no turning.
            if on_wire && next_way != way {
                continue;
            }
            let next = (cell.0 + step.0, cell.1 + step.1);
            if next.0 < within[0] || next.1 < within[1] || next.0 > within[2] || next.1 > within[3]
            {
                continue;
            }
            let arrives = to.contains(&next);
            let over = if arrives { None } else { across(next) };
            match over {
                // Only square to it.
                Some(runs) if runs != next_way % 2 => {}
                Some(_) => continue,
                None if !arrives && taken(next) => continue,
                None => {}
            }
            let cost = cost
                + 1
                + if next_way == way { 0 } else { BEND }
                + if over.is_some() { ACROSS } else { 0 };
            if best
                .get(&(next, next_way))
                .is_none_or(|known| cost < *known)
            {
                best.insert((next, next_way), cost);
                came.insert((next, next_way), (cell, way));
                if arrives {
                    let mut path = vec![next];
                    let mut at = (next, next_way);
                    while let Some(before) = came.get(&at) {
                        path.push(before.0);
                        at = *before;
                    }
                    path.reverse();
                    return Some(path);
                }
                open.push(Reverse((cost, next, next_way)));
            }
        }
    }
    None
}

/// A path of cells as wires: one for each straight run.
fn wires_of(path: &[Cell]) -> Vec<[i32; 4]> {
    let mut wires = Vec::new();
    let mut start = 0;
    for index in 1..path.len() {
        let last = index + 1 == path.len();
        let turns = !last
            && (
                path[index + 1].0 - path[index].0,
                path[index + 1].1 - path[index].1,
            ) != (
                path[index].0 - path[index - 1].0,
                path[index].1 - path[index - 1].1,
            );
        if last || turns {
            wires.push([path[start].0, path[start].1, path[index].0, path[index].1]);
            start = index;
        }
    }
    wires
}

/// Draws these nets as wires where that can be done well, the shortest
/// first. Returns the nets it drew. The nets must have no wires yet.
pub(crate) fn route(circuit: &mut Circuit, nets: &[String]) -> Vec<String> {
    route_across(circuit, nets, false).0
}

/// As [`route`], and where `crossing` is allowed a wire may go across
/// one drawn before it, straight and square to it, when the way round
/// is much longer. Returns the nets drawn, and each crossing as the net
/// that went across and the one it went across.
pub(crate) fn route_across(
    circuit: &mut Circuit,
    nets: &[String],
    crossing: bool,
) -> (Vec<String>, Vec<(String, String)>) {
    let (_, geometry) = Scene::with_geometry(circuit);
    // What is in the way of every net, counted so that what a net draws
    // at its own pins can be taken out while that net is drawn.
    let mut taken: HashMap<Cell, u32> = HashMap::new();
    let mut marks: BTreeMap<&str, Vec<Cell>> = BTreeMap::new();
    for shape in &geometry.shapes {
        let by = match shape.kind {
            ShapeKind::Symbol => 0.5,
            ShapeKind::Label => 0.3,
            ShapeKind::Wire | ShapeKind::Frame => continue,
        };
        for cell in cells(shape.bounds, by) {
            *taken.entry(cell).or_default() += 1;
            if shape.mark && !shape.owner.starts_with("net:") {
                marks.entry(&shape.note).or_default().push(cell);
            }
        }
    }
    // Where a way is looked for at all: about the pins of the nets to
    // draw. A wire is in the way only there.
    let mine = || geometry.pins.iter().filter(|pin| nets.contains(&pin.net));
    let edge = |of: usize, least: bool| {
        mine()
            .map(|pin| pin.at[of])
            .fold(if least { f64::MAX } else { f64::MIN }, |all, one| {
                if least { all.min(one) } else { all.max(one) }
            })
    };
    let reach = [
        edge(0, true) - 9.0,
        edge(1, true) - 9.0,
        edge(0, false) + 9.0,
        edge(1, false) + 9.0,
    ];
    for wire in geometry
        .shapes
        .iter()
        .filter(|shape| shape.kind == ShapeKind::Wire)
    {
        for cell in along(wire.bounds, reach) {
            *taken.entry(cell).or_default() += 1;
        }
    }
    // The step out of every pin is its own net's.
    for pin in &geometry.pins {
        let out = (
            (pin.at[0] + pin.facing[0]) as i32,
            (pin.at[1] + pin.facing[1]) as i32,
        );
        *taken.entry(out).or_default() += 1;
        marks.entry(&pin.net).or_default().push(out);
    }

    let mut ends: Vec<(i32, &String, Vec<End>)> = Vec::new();
    for net in nets {
        let pins: Vec<(Cell, usize)> = geometry
            .pins
            .iter()
            .filter(|pin| pin.net == *net)
            .map(|pin| ((pin.at[0] as i32, pin.at[1] as i32), way_of(pin.facing)))
            .collect();
        if pins.len() < 2 {
            continue;
        }
        let xs = pins.iter().map(|(cell, _)| cell.0);
        let ys = pins.iter().map(|(cell, _)| cell.1);
        let span = xs.clone().max().unwrap_or(0) - xs.min().unwrap_or(0)
            + ys.clone().max().unwrap_or(0)
            - ys.min().unwrap_or(0);
        ends.push((span, net, pins));
    }
    ends.sort();

    let mut drawn = Vec::new();
    let mut wires: BTreeMap<String, Vec<[i32; 4]>> = BTreeMap::new();
    // The straight middles of the wires drawn here: whose, and which way.
    let mut runs: HashMap<Cell, (String, usize)> = HashMap::new();
    let mut crossings: Vec<(String, String)> = Vec::new();
    for (span, net, mut pins) in ends {
        // While this net is drawn, what it draws at its pins is not there.
        let own = marks.get(net.as_str()).cloned().unwrap_or_default();
        for cell in &own {
            if let Some(count) = taken.get_mut(cell) {
                *count -= 1;
            }
        }
        let xs: Vec<i32> = pins.iter().map(|(cell, _)| cell.0).collect();
        let ys: Vec<i32> = pins.iter().map(|(cell, _)| cell.1).collect();
        let within = [
            xs.iter().min().unwrap_or(&0) - 8,
            ys.iter().min().unwrap_or(&0) - 8,
            xs.iter().max().unwrap_or(&0) + 8,
            ys.iter().max().unwrap_or(&0) + 8,
        ];
        let blocked = |cell: Cell| taken.get(&cell).is_some_and(|count| *count > 0);
        // A wire may be gone across where only it is in the way.
        let over = |cell: Cell| {
            runs.get(&cell)
                .filter(|_| crossing && taken.get(&cell).is_some_and(|count| *count == 1))
                .map(|(_, way)| *way)
        };

        // From the leftmost pin, each further pin is joined to what is
        // drawn so far.
        pins.sort();
        let step = |(cell, way): (Cell, usize)| (cell.0 + WAYS[way].0, cell.1 + WAYS[way].1);
        let (first, rest) = pins.split_first().expect("two pins or more");
        // What is drawn so far, to join: not the pins themselves, which
        // a wire reaches only from their own way out.
        let mut tree: HashSet<Cell> = HashSet::from([step(*first)]);
        let mut paths: Vec<Vec<Cell>> = vec![vec![first.0, step(*first)]];
        let mut length = 0;
        let mut whole = !blocked(step(*first));
        let mut left: Vec<(Cell, usize)> = rest.to_vec();
        while whole && !left.is_empty() {
            // The pin nearest to what is drawn goes next.
            let near = |pin: &(Cell, usize)| {
                tree.iter()
                    .map(|cell| (cell.0 - pin.0.0).abs() + (cell.1 - pin.0.1).abs())
                    .min()
                    .unwrap_or(0)
            };
            let next = (0..left.len())
                .min_by_key(|index| near(&left[*index]))
                .expect("a pin left");
            let pin = left.remove(next);
            let out = step(pin);
            if blocked(out) && !tree.contains(&out) {
                whole = false;
                break;
            }
            match find(out, pin.1, &tree, &blocked, &over, within) {
                Some(path) => {
                    length += path.len();
                    // Where it went across a wire, nothing of it joins.
                    tree.extend(path.iter().filter(|cell| !runs.contains_key(cell)));
                    let mut cells = vec![pin.0];
                    cells.extend(path);
                    paths.push(cells);
                }
                None => whole = false,
            }
        }
        // A wire that wanders is harder to follow than a name.
        if whole && length > 3 * usize::try_from(span).unwrap_or(0) + 12 {
            whole = false;
        }
        if whole {
            let mut pieces: BTreeSet<[i32; 4]> = BTreeSet::new();
            for path in &paths {
                pieces.extend(wires_of(path));
            }
            // What it went across, and where it can be gone across in
            // turn: the middles of its straight runs, not its bends,
            // its ends or where it branches.
            let mut passed: BTreeSet<Cell> = BTreeSet::new();
            let mut mine: HashMap<Cell, Option<usize>> = HashMap::new();
            for path in &paths {
                for (index, cell) in path.iter().enumerate() {
                    if runs.contains_key(cell) {
                        passed.insert(*cell);
                    }
                    let way = (index > 0 && index + 1 < path.len())
                        .then(|| {
                            let (a, b) = (path[index - 1], path[index + 1]);
                            if a.1 == b.1 {
                                Some(0)
                            } else if a.0 == b.0 {
                                Some(1)
                            } else {
                                None
                            }
                        })
                        .flatten();
                    mine.entry(*cell)
                        .and_modify(|known| *known = None)
                        .or_insert(way);
                }
            }
            for cell in passed {
                if let Some((other, _)) = runs.remove(&cell) {
                    crossings.push((net.clone(), other));
                }
            }
            for (cell, way) in mine {
                if let Some(way) = way
                    && taken.get(&cell).is_none_or(|count| *count == 0)
                {
                    runs.insert(cell, (net.clone(), way));
                }
            }
            for cell in &tree {
                *taken.entry(*cell).or_default() += 1;
            }
            wires.insert(net.clone(), pieces.into_iter().collect());
            drawn.push(net.clone());
        } else {
            for cell in &own {
                *taken.entry(*cell).or_default() += 1;
            }
        }
    }

    for (name, pieces) in wires {
        if let Some(net) = circuit.nets.iter_mut().find(|net| net.name == name) {
            net.wires = pieces;
        }
    }
    (drawn, crossings)
}
