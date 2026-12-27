//! Splitting a circuit into parts whose devices are solved apart
//! (`docs/live.md`). Devices that move each other within a step are
//! solved together, and that costs as the cube of how many voltages
//! they have between them; in a circuit of capacitors and resistors
//! everything moves everything a little, so an amplifier of eight
//! valves is one group. A [`Cut`] lets one side of a node see it a step
//! late, after which the two sides are groups of their own.
//!
//! Where to cut is looked for here by trying: every node, with one or
//! two of the things joined to it moved to the far side. A cut is kept
//! in the proposal only if the model still settles, what it does to a
//! small signal is within what is asked of the uncut model's, a loud
//! sine comes out of it as it does out of the uncut model (a cut that
//! settles at rest need not when a device is driven to where it takes
//! more, or gives way less), and only if it makes the solving cheaper.
//! That is a proposal and no
//! more: whether a split model is the circuit is judged against
//! ngspice, with the knobs turned and the signal large, by whoever
//! asked (`live::split` of the backend). Nothing here is done while a
//! model plays.

use crate::compile::{Wanted, compile};
use crate::deck::{Cut, Deck, Element};
use crate::runtime::Runtime;

/// The frequencies a cut model's small-signal gain is compared at, in
/// hertz.
pub const FREQUENCIES: [f64; 9] = [
    40.0, 100.0, 250.0, 600.0, 1500.0, 3500.0, 7000.0, 10_000.0, 14_000.0,
];
/// The most things joined to a node that one cut moves together.
pub const TOGETHER: usize = 2;
/// How much more than the uncut model a cut one may grow in a step and
/// still be taken to settle: what the measure of it is good to.
pub const SETTLES: f64 = 1e-4;
/// The sine the cut and the uncut model are played to be compared: its
/// frequency in hertz, and for how many samples.
pub const SINE: f64 = 1000.0;
pub const PLAYED: usize = 720;
/// How far what comes out of a cut model for that sine may be from
/// what comes out of the uncut one, as a share of it, the difference
/// taken sample by sample. Ours, and wide: it is there to find a cut
/// that goes wrong when the circuit is driven, and how near a split
/// model is to the circuit is for ngspice to say.
pub const OFF: f64 = 0.1;

/// What was found for a circuit.
#[derive(Debug, Clone, PartialEq)]
pub struct Split {
    /// The cuts proposed, in the order they are made: none where no cut
    /// that keeps within what was asked makes the solving cheaper.
    pub cuts: Vec<Cut>,
    /// How many voltages the devices of each group have between them,
    /// uncut and cut.
    pub before: Vec<usize>,
    pub after: Vec<usize>,
    /// The most the cut model's gain for a small signal differs from
    /// the uncut model's at [`FREQUENCIES`], in decibels.
    pub differs: f64,
    /// The most what comes out of the cut model for a sine of the
    /// levels asked is from what comes out of the uncut model, as a
    /// share of that.
    pub off: f64,
    /// How many cuts were tried one at a time, and how many of them
    /// kept within what was asked.
    pub tried: usize,
    pub kept: usize,
}

impl Split {
    /// What solving a step costs, cut over uncut: each group as the
    /// cube of its voltages.
    #[must_use]
    pub fn share(&self) -> f64 {
        cost(&self.after) / cost(&self.before).max(1.0)
    }
}

#[allow(clippy::cast_precision_loss)]
fn cost(groups: &[usize]) -> f64 {
    groups.iter().map(|ports| (*ports as f64).powi(3)).sum()
}

struct Tried {
    groups: Vec<usize>,
    gains: Vec<f64>,
    grows: f64,
    /// What came out of it for a sine of each level asked.
    played: Vec<Vec<f64>>,
}

/// A deck with some cuts, compiled and looked at about its rest, and
/// played a sine of each of some levels, in volts.
fn tried(deck: &Deck, wanted: &Wanted, cuts: &[Cut], levels: &[f64]) -> Option<Tried> {
    let mut deck = deck.clone();
    for (number, cut) in cuts.iter().enumerate() {
        deck.cut(cut, number).ok()?;
    }
    let model = compile(&deck, wanted).ok()?;
    let groups = model
        .blocks
        .iter()
        .map(|block| {
            block
                .iter()
                .map(|device| model.devices[*device].size())
                .sum()
        })
        .collect();
    let mut runtime = Runtime::new(model);
    if !runtime.rested() {
        return None;
    }
    let gains = FREQUENCIES
        .iter()
        .map(|hertz| runtime.response(*hertz).0)
        .collect();
    let grows = runtime.grows();
    let mut played = Vec::new();
    for level in levels {
        #[allow(clippy::cast_precision_loss)]
        let input: Vec<f64> = (0..PLAYED)
            .map(|n| level * (core::f64::consts::TAU * SINE * n as f64 / wanted.rate).sin())
            .collect();
        let mut output = vec![0.0; PLAYED];
        runtime.rest();
        runtime.process(&input, &mut output);
        played.push(output);
    }
    Some(Tried {
        groups,
        gains,
        grows,
        played,
    })
}

/// How far what came out of one model is from what came out of
/// another, as a share of the other's: the root of the mean square of
/// the difference over that of the other, the worst of the levels.
fn off(ours: &[Vec<f64>], theirs: &[Vec<f64>]) -> f64 {
    let square = |samples: &mut dyn Iterator<Item = f64>| samples.map(|x| x * x).sum::<f64>();
    ours.iter()
        .zip(theirs)
        .map(|(ours, theirs)| {
            let apart = square(&mut ours.iter().zip(theirs).map(|(a, b)| a - b));
            let of = square(&mut theirs.iter().copied());
            let off = (apart / of.max(f64::MIN_POSITIVE)).sqrt();
            if off.is_finite() { off } else { f64::INFINITY }
        })
        .fold(0.0, f64::max)
}

/// How far two models' gains are apart at the most, in decibels.
fn apart(ours: &[f64], theirs: &[f64]) -> f64 {
    ours.iter()
        .zip(theirs)
        .map(|(ours, theirs)| {
            let apart = (20.0 * (ours / theirs).log10()).abs();
            if apart.is_finite() {
                apart
            } else {
                f64::INFINITY
            }
        })
        .fold(0.0, f64::max)
}

/// Looks for cuts that make a circuit cheaper to solve and leave what
/// it does to a small signal within `within` decibels of the uncut
/// model's, and what comes out of it for a sine of each of `levels`
/// volts within [`OFF`] of what comes out of the uncut model, as its
/// controls stand.
pub fn propose(
    deck: &Deck,
    wanted: &Wanted,
    within: f64,
    levels: &[f64],
) -> Result<Split, Vec<String>> {
    compile(deck, wanted)?;
    let Some(whole) = tried(deck, wanted, &[], levels) else {
        return Err(vec![
            "the circuit comes to no rest in the live model, so no cut of it can be judged"
                .to_owned(),
        ]);
    };
    let mut found = Split {
        cuts: Vec::new(),
        before: whole.groups.clone(),
        after: whole.groups.clone(),
        differs: 0.0,
        off: 0.0,
        tried: 0,
        kept: 0,
    };
    // The nodes a source holds are no place for a cut: nothing joined
    // to one moves another through it.
    let held: Vec<&str> = deck
        .elements
        .iter()
        .filter_map(|element| match element {
            Element::Source { a, b, .. } if b == "0" => Some(a.as_str()),
            Element::Source { a, b, .. } if a == "0" => Some(b.as_str()),
            _ => None,
        })
        .collect();
    let outer = |element: &Element| element.name().split('.').next().unwrap_or("").to_owned();
    let mut nodes: Vec<&str> = deck
        .elements
        .iter()
        .flat_map(Element::nodes)
        .filter(|node| *node != "0" && !held.contains(node))
        .collect();
    nodes.sort_unstable();
    nodes.dedup();
    let good = |one: &Tried| {
        one.grows <= whole.grows.max(1.0) + SETTLES
            && apart(&one.gains, &whole.gains) <= within
            && off(&one.played, &whole.played) <= OFF
    };
    // Each cut by itself, the ones that keep within what is asked with
    // how far they are from the whole.
    let mut alone: Vec<(f64, Cut)> = Vec::new();
    for node in nodes {
        let mut joined: Vec<String> = deck
            .elements
            .iter()
            .filter(|element| element.nodes().contains(&node))
            .map(outer)
            .collect();
        joined.sort_unstable();
        joined.dedup();
        let mut moved: Vec<Vec<String>> = joined.iter().map(|one| vec![one.clone()]).collect();
        if TOGETHER >= 2 {
            for (at, one) in joined.iter().enumerate() {
                for other in &joined[at + 1..] {
                    moved.push(vec![one.clone(), other.clone()]);
                }
            }
        }
        for moved in moved {
            if moved.len() >= joined.len() {
                continue;
            }
            let cut = Cut {
                node: node.to_owned(),
                moved,
            };
            found.tried += 1;
            // By itself only about its rest: playing it is kept for
            // the ones that are put together.
            if let Some(one) = tried(deck, wanted, core::slice::from_ref(&cut), &[])
                && good(&one)
            {
                alone.push((apart(&one.gains, &whole.gains), cut));
            }
        }
    }
    found.kept = alone.len();
    alone.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    // Together, the nearest first: one cut seldom parts two groups, for
    // they are joined by their supply as well as by the signal.
    let mut cuts: Vec<Cut> = Vec::new();
    let mut groups = whole.groups.clone();
    for (_, cut) in alone {
        cuts.push(cut);
        match tried(deck, wanted, &cuts, levels) {
            Some(one) if good(&one) && cost(&one.groups) <= cost(&groups) => groups = one.groups,
            _ => {
                cuts.pop();
            }
        }
    }
    // And without each that the others do as well without.
    let mut at = cuts.len();
    while at > 0 {
        at -= 1;
        let mut without = cuts.clone();
        without.remove(at);
        if let Some(one) = tried(deck, wanted, &without, levels)
            && good(&one)
            && cost(&one.groups) <= cost(&groups)
        {
            cuts = without;
            groups = one.groups;
        }
    }
    if cost(&groups) < cost(&whole.groups)
        && let Some(one) = tried(deck, wanted, &cuts, levels)
    {
        found.differs = apart(&one.gains, &whole.gains);
        found.off = off(&one.played, &whole.played);
        found.after = one.groups;
        found.cuts = cuts;
    }
    Ok(found)
}
