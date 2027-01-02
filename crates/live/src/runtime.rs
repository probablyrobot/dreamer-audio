//! What plays a compiled model. Everything it needs is made when the
//! model is loaded; after that a block is arithmetic on buffers that
//! are there: no allocation, no lock, nothing that waits.
//!
//! A sample is one step of the linear part, and between its two halves
//! the devices' own equations, solved by Newton's method from where
//! the last sample left them: a group of devices at a time, in the
//! order the compiler found, each step held to what a junction allows.
//! What a junction holds is solved with what it carries: the change of
//! its charge over a step is one more current, by the same rule the
//! capacitors are stepped with.
//! The solver stops at [`CAP`] steps: a sample it has no answer for
//! keeps the devices' last answer, and is counted.

use crate::device::{Device, MEMO, WIDEST};
use crate::linear::{dot, inverse, solve_in_place, solve_one};
use crate::model::Compiled;
use crate::over::Half;

/// A control is followed with this time constant, in seconds, so that a
/// knob turned by steps is heard as turned.
pub const SMOOTHING: f64 = 0.02;
/// The matrices are worked out again at most once in this many steps.
pub const BLOCK: usize = 64;
/// The most steps the solver takes for one group of devices in one
/// sample.
pub const CAP: u32 = 16;
/// A step the solver has no answer for within its cap is taken in
/// parts, each from the one before, and no part is shorter than one in
/// this many: a jump that is not found in so many has no answer here.
pub const PARTS: f64 = 64.0;
/// How many steps a small disturbance is followed for, after as many
/// to let what dies away do so, to say how much it grows in a step.
pub const GROWN_OVER: usize = 1500;
/// The devices' voltages are solved to within this, in volts: the
/// microvolt ngspice asks of a voltage at the least, without the
/// thousandth of the voltage itself that ngspice allows besides.
pub const WITHIN: f64 = 1e-6;
/// A step of the solver shorter than this, in volts, is its last: what
/// is then left to go is the step squared over twice a junction's
/// thermal voltage at most, which is less than [`WITHIN`], and the
/// devices' currents are taken along their slopes.
pub const SHORT: f64 = 2.2e-4;
/// A device whose currents change this little with its voltages, as a
/// share of what moves any voltage, is left out of the solver's
/// equations for that step: its voltages follow the others'. An op-amp's
/// clamps are so until it reaches a supply. What that leaves of a step
/// is this share of it: of a last step, shorter than [`SHORT`], less
/// than [`WITHIN`]; a longer step is taken again.
pub const ASLEEP: f64 = 1e-3;
/// One voltage is another's so many times over, but for what their own
/// two currents do to it, when what every other current does to the
/// one is that many times what it does to the other to within this
/// share of the most any of them does: some thousands of times what
/// the arithmetic itself leaves, and nothing that is heard.
pub const TWINNED: f64 = 1e-12;
/// No voltage.
const NONE: usize = usize::MAX;
/// A state smaller than this is nothing: numbers that small are slow on
/// some processors, and are no sound.
const NOTHING: f64 = 1e-30;

/// A row of the solver's equations, less the one of its own voltage:
/// what each voltage that is awake does to this one through its
/// device's currents, `by` being what each current moves this voltage
/// by, and a device's slopes a column, or as many side by side as it
/// has voltages.
#[inline]
fn fill(line: &mut [f64], by: &[f64], woken: &[(usize, usize)], slopes: &[f64]) {
    let mut column = 0;
    for &(o, width) in woken {
        if width == 1 {
            line[column] = -by[o] * slopes[o * WIDEST];
        } else if width == 2 {
            let slopes = &slopes[o * WIDEST..o * WIDEST + 4];
            let (top, low) = (by[o], by[o + 1]);
            line[column] = -(top * slopes[0] + low * slopes[2]);
            line[column + 1] = -(top * slopes[1] + low * slopes[3]);
        } else {
            let slopes = &slopes[o * WIDEST..o * WIDEST + width * width];
            for c in 0..width {
                line[column + c] = -(0..width)
                    .map(|r| by[o + r] * slopes[r * width + c])
                    .sum::<f64>();
            }
        }
        column += width;
    }
}

/// What the steps of the voltages that are awake carry over to one that
/// is not, through their devices' currents.
#[inline]
fn carried(by: &[f64], woken: &[(usize, usize)], slopes: &[f64], moved: &[f64]) -> f64 {
    let (mut step, mut column) = (0.0, 0);
    for &(o, width) in woken {
        if width == 1 {
            step += by[o] * slopes[o * WIDEST] * moved[column];
        } else if width == 2 {
            let slopes = &slopes[o * WIDEST..o * WIDEST + 4];
            let (top, low) = (by[o], by[o + 1]);
            step += (top * slopes[0] + low * slopes[2]) * moved[column]
                + (top * slopes[1] + low * slopes[3]) * moved[column + 1];
        } else {
            let slopes = &slopes[o * WIDEST..o * WIDEST + width * width];
            for c in 0..width {
                step += (0..width)
                    .map(|r| by[o + r] * slopes[r * width + c])
                    .sum::<f64>()
                    * moved[column + c];
            }
        }
        column += width;
    }
    step
}

/// A voltage that follows another's in a step of the solver: two diodes
/// back to back are at the same voltage, one of them the other way up,
/// but for what each loses in its own resistance, and so are the two
/// clamps of an amplifier's output. What every current but their own
/// two does to this one is `times` what it does to the other, `of`;
/// the other's own current does `other` more to this one than that,
/// and this one's own `own` more. `of` is [`NONE`] for a voltage that
/// follows no other.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Twin {
    of: usize,
    times: f64,
    other: f64,
    own: f64,
}

/// What the solver's equations for each group of devices are made of,
/// which follows from which of a group's devices are awake and from
/// nothing else: so it is kept from one step of the solver to the next,
/// and made again only when a device wakes or goes to sleep, or the
/// controls have moved.
///
/// Every group's part of a list lies in one row with the others', a
/// group after a group, with room for all its voltages or devices: the
/// groups are solved one after another at every step, and what they
/// read then is side by side.
#[derive(Debug, Clone, Default)]
struct Lists {
    groups: Vec<Group>,
    /// By device: which were awake when the rest was made, and those
    /// that were, where each one's voltages begin and how many they
    /// are.
    woke: Vec<bool>,
    woken: Vec<(usize, usize)>,
    /// By voltage: those in the equations, and those not.
    awake: Vec<usize>,
    asleep: Vec<usize>,
    /// The voltages that are solved for, and where each is among those
    /// awake.
    kept: Vec<usize>,
    kept_at: Vec<usize>,
    /// The ones that follow another that is awake: where each is among
    /// those awake, which voltage it is, and where the one it follows
    /// is among those awake.
    follows: Vec<(usize, usize, usize)>,
}

/// Where a group's part of each list begins, among the voltages and
/// among the devices; how many of each it holds now; and whether they
/// are made of the devices that were last awake.
#[derive(Debug, Clone, Copy, Default)]
struct Group {
    volts: usize,
    devices: usize,
    made: bool,
    awake: usize,
    asleep: usize,
    woken: usize,
    kept: usize,
    follows: usize,
}

/// A group's lists, as they are now.
struct Listed<'a> {
    awake: &'a [usize],
    asleep: &'a [usize],
    woken: &'a [(usize, usize)],
    kept: &'a [usize],
    kept_at: &'a [usize],
    follows: &'a [(usize, usize, usize)],
}

const ALONE: Twin = Twin {
    of: NONE,
    times: 0.0,
    other: 0.0,
    own: 0.0,
};

/// What the solver has done since it was last asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Solved {
    /// Steps of the model in which devices were solved.
    pub steps: u64,
    /// Steps of the solver in all: for each step of the model, the most
    /// any of its groups took.
    pub iterations: u64,
    /// The most the solver took for one step of the model.
    pub worst: u32,
    /// Steps of the model the solver had no answer for within its cap,
    /// which kept the devices' last answer.
    pub held: u64,
}

/// A model being played.
#[derive(Debug, Clone)]
pub struct Runtime {
    model: Compiled,
    rows: usize,
    columns: usize,
    ports: usize,
    /// As the controls stand.
    step: Vec<f64>,
    state: Vec<f64>,
    /// What each row comes to in the step being made.
    line: Vec<f64>,
    /// Where each control is, and where it is going.
    now: Vec<f64>,
    target: Vec<f64>,
    /// Whether `step` is of `now`.
    current: bool,
    // Room to work in.
    ohms: Vec<f64>,
    change: Vec<f64>,
    square: Vec<f64>,
    side: Vec<f64>,
    /// How many times the controls stood where the circuit has no
    /// answer, and the matrices were left as they were.
    refused: u32,
    /// Where each device's voltages begin, and which of a group's they
    /// are.
    first: Vec<usize>,
    spans: Vec<(usize, usize)>,
    members: Vec<Vec<usize>>,
    /// For each voltage, where its device's begin and how many they
    /// are.
    owner: Vec<(usize, usize)>,
    /// The voltages a step ago, to begin the solver from where they
    /// are heading.
    before: Vec<f64>,
    /// The most each current moves any voltage, as the controls stand.
    reach: Vec<f64>,
    /// What each group's equations are made of, as its devices were
    /// last awake: taken out while a step of the solver is made of
    /// them, and put back.
    lists: Option<Box<Lists>>,
    moved: Vec<f64>,
    /// Which voltages follow another's as the controls stand; where
    /// each voltage that is awake is among those; and room for the
    /// fewer equations.
    twins: Vec<Twin>,
    each: bool,
    afresh: bool,
    column: Vec<usize>,
    fewer: Vec<f64>,
    right: Vec<f64>,
    across: Vec<f64>,
    /// The devices' voltages and currents, and the last the solver had
    /// an answer for.
    volts: Vec<f64>,
    amps: Vec<f64>,
    slopes: Vec<f64>,
    held_volts: Vec<f64>,
    held_amps: Vec<f64>,
    /// For a step taken in parts ([`PARTS`]): what the last answer is
    /// wrong by at this step, and the answer of the part before.
    rest: Vec<f64>,
    part: Vec<f64>,
    /// Which devices hold charge; each junction's charge and the
    /// current that changing it takes, as the solver last had them and
    /// as the last step left them; and two over a step's time.
    charged: Vec<bool>,
    charge: Vec<f64>,
    flow: Vec<f64>,
    held_charge: Vec<f64>,
    held_flow: Vec<f64>,
    holds: Vec<f64>,
    /// What each junction remembers between two askings.
    memo: Vec<f64>,
    twice: f64,
    // The solver's room.
    wrong: Vec<f64>,
    jacobian: Vec<f64>,
    tried: Vec<f64>,
    solved: Solved,
    rested: bool,
    /// The halves of oversampling, the nearest the sound first.
    halves: Vec<Half>,
}

impl Runtime {
    /// Makes everything a model needs, and puts it at rest: every
    /// capacitor charged and every inductor carrying what the supplies
    /// alone give it, where that is settled.
    pub fn new(model: Compiled) -> Self {
        let (rows, columns, ports) = (model.rows(), model.columns(), model.ports());
        let variables = model.variables;
        let now: Vec<f64> = model.controls.iter().map(|control| control.at).collect();
        let mut first = Vec::new();
        let mut at = 0;
        for device in &model.devices {
            first.push(at);
            at += device.size();
        }
        let members: Vec<Vec<usize>> = model
            .blocks
            .iter()
            .map(|block| {
                block
                    .iter()
                    .flat_map(|device| {
                        first[*device]..first[*device] + model.devices[*device].size()
                    })
                    .collect()
            })
            .collect();
        let lists = {
            let (mut volts, mut devices) = (0, 0);
            let mut groups = Vec::with_capacity(model.blocks.len());
            for (block, members) in model.blocks.iter().zip(&members) {
                groups.push(Group {
                    volts,
                    devices,
                    ..Group::default()
                });
                volts += members.len();
                devices += block.len();
            }
            Lists {
                groups,
                woke: vec![false; devices],
                woken: vec![(0, 0); devices],
                awake: vec![0; volts],
                asleep: vec![0; volts],
                kept: vec![0; volts],
                kept_at: vec![0; volts],
                follows: vec![(0, 0, 0); volts],
            }
        };
        let owner = model
            .devices
            .iter()
            .zip(&first)
            .flat_map(|(device, first)| vec![(*first, device.size()); device.size()])
            .collect();
        let halves = (0..model.over.trailing_zeros() as usize)
            .map(|level| Half::new(level, model.rate))
            .collect();
        let mut runtime = Self {
            rows,
            columns,
            ports,
            step: model.whole.clone(),
            state: vec![0.0; model.states],
            line: vec![0.0; rows],
            target: now.clone(),
            now,
            current: false,
            ohms: vec![1.0; variables],
            change: vec![0.0; variables],
            square: vec![0.0; variables * variables],
            side: vec![0.0; variables * columns],
            refused: 0,
            spans: first
                .iter()
                .zip(&model.devices)
                .map(|(first, device)| (*first, device.size()))
                .collect(),
            first,
            members,
            owner,
            before: vec![0.0; ports],
            reach: vec![0.0; ports],
            lists: Some(Box::new(lists)),
            moved: vec![0.0; ports],
            twins: vec![ALONE; ports],
            each: false,
            afresh: false,
            column: vec![NONE; ports],
            fewer: vec![0.0; ports * ports],
            right: vec![0.0; ports],
            across: vec![0.0; ports],
            volts: vec![0.0; ports],
            amps: vec![0.0; ports],
            slopes: vec![0.0; ports * WIDEST],
            held_volts: vec![0.0; ports],
            held_amps: vec![0.0; ports],
            rest: vec![0.0; ports],
            part: vec![0.0; ports],
            charged: model.devices.iter().map(Device::charged).collect(),
            charge: vec![0.0; ports],
            flow: vec![0.0; ports],
            held_charge: vec![0.0; ports],
            held_flow: vec![0.0; ports],
            holds: vec![0.0; ports * WIDEST],
            memo: vec![0.0; ports * MEMO],
            twice: 2.0 * model.stepped(),
            wrong: vec![0.0; ports],
            jacobian: vec![0.0; ports * ports],
            tried: vec![0.0; ports],
            solved: Solved::default(),
            rested: false,
            halves,
            model,
        };
        runtime.rebuild();
        runtime.rest();
        runtime
    }

    pub fn model(&self) -> &Compiled {
        &self.model
    }

    /// About how many bytes a copy of it takes: its matrices, which
    /// are nearly all of it.
    pub fn weighs(&self) -> usize {
        8 * (self.model.whole.len()
            + self.model.left.len()
            + self.model.right.len()
            + self.model.between.len()
            + 2 * self.step.len()
            + self.square.len()
            + self.jacobian.len()
            + self.fewer.len())
    }

    /// How many controls there are.
    pub fn controls(&self) -> usize {
        self.model.controls.len()
    }

    /// Where a control is going. One that is not there is not set.
    pub fn set(&mut self, control: usize, position: f64) {
        if let Some(target) = self.target.get_mut(control)
            && position.is_finite()
        {
            *target = position;
        }
    }

    /// Where a control is now, on its way to where it was set.
    pub fn position(&self, control: usize) -> Option<f64> {
        self.now.get(control).copied()
    }

    /// Puts every control where it is going at once, with nothing
    /// followed, and the circuit at rest there.
    pub fn settle(&mut self) {
        self.now.copy_from_slice(&self.target);
        self.current = false;
        self.rebuild();
        self.rest();
    }

    pub fn refused(&self) -> u32 {
        self.refused
    }

    /// Whether the circuit was found a state of rest.
    pub fn rested(&self) -> bool {
        self.rested
    }

    /// The voltages its devices are at, in their order.
    pub fn voltages(&self) -> &[f64] {
        &self.volts
    }

    /// How many of the devices' voltages follow another's as the
    /// controls stand, and are not solved for themselves.
    pub fn following(&self) -> usize {
        self.twins.iter().filter(|twin| twin.of != NONE).count()
    }

    /// Solves for every voltage itself from here on, those that follow
    /// another's too: the same equations with more unknowns, which is
    /// what the fewer are checked against.
    pub fn solve_each(&mut self) {
        self.each = true;
        self.twins.fill(ALONE);
        self.unlist();
    }

    /// Makes what the equations are made of again at every step of the
    /// solver from here on, and keeps none of it: what keeping it is
    /// checked against, and the same samples.
    pub fn list_each(&mut self) {
        self.afresh = true;
    }

    /// What the groups' equations are made of is made again at their
    /// next step: which voltage follows which is another matter now.
    fn unlist(&mut self) {
        for group in self.lists.iter_mut().flat_map(|lists| &mut lists.groups) {
            group.made = false;
        }
    }

    /// What the solver has done since this was last asked.
    pub fn solved(&mut self) -> Solved {
        core::mem::take(&mut self.solved)
    }

    /// How much later a sound comes out than it went in, in samples:
    /// what the filters of oversampling take. Nothing where the model
    /// steps once a sample.
    pub fn delay(&self) -> usize {
        self.halves.iter().map(Half::delay).sum()
    }

    /// The state the circuit comes to with no input, where it comes to
    /// one: the supplies have charged what they charge, and the devices
    /// carry what they carry then. False, and the state nothing, where
    /// it has no settled state (a capacitor that nothing discharges) or
    /// none is found.
    pub fn rest(&mut self) -> bool {
        let (n, p, columns) = (self.model.states, self.ports, self.columns);
        self.state.fill(0.0);
        self.volts.fill(0.0);
        self.amps.fill(0.0);
        self.held_volts.fill(0.0);
        self.held_amps.fill(0.0);
        self.before.fill(0.0);
        for half in &mut self.halves {
            half.clear();
        }
        self.rested = false;
        self.still();
        // The state that is its own next: (1 - A) s = b + C i, b being
        // what the one gives and i the devices' currents.
        let mut system = vec![0.0; n * n];
        for row in 0..n {
            for column in 0..n {
                system[row * n + column] =
                    f64::from(u8::from(row == column)) - self.step[row * columns + column];
            }
        }
        let Ok(settled) = inverse(&system, n) else {
            return false;
        };
        // The state from the one, and from each current.
        let from = |column: usize| -> Vec<f64> {
            (0..n)
                .map(|row| {
                    (0..n)
                        .map(|k| settled[row * n + k] * self.step[k * columns + column])
                        .sum()
                })
                .collect()
        };
        let by_one = from(n + 1);
        let by_current: Vec<Vec<f64>> = (0..p).map(|j| from(n + 2 + j)).collect();
        if p > 0 {
            // The devices' voltages are then `fixed` and `moved` times
            // their currents.
            let row = |i: usize| &self.step[(n + 1 + i) * columns..(n + 2 + i) * columns];
            let fixed: Vec<f64> = (0..p)
                .map(|i| row(i)[n + 1] + (0..n).map(|k| row(i)[k] * by_one[k]).sum::<f64>())
                .collect();
            let moved: Vec<f64> = (0..p * p)
                .map(|at| {
                    let (i, j) = (at / p, at % p);
                    row(i)[n + 2 + j] + (0..n).map(|k| row(i)[k] * by_current[j][k]).sum::<f64>()
                })
                .collect();
            if !self.at_rest(&fixed, &moved) {
                self.volts.fill(0.0);
                self.amps.fill(0.0);
                self.still();
                return false;
            }
            self.still();
        }
        for row in 0..n {
            let sum = by_one[row]
                + (0..p)
                    .map(|j| by_current[j][row] * self.amps[j])
                    .sum::<f64>();
            if !sum.is_finite() {
                self.state.fill(0.0);
                return false;
            }
            self.state[row] = sum;
        }
        self.held_volts.copy_from_slice(&self.volts);
        self.held_amps.copy_from_slice(&self.amps);
        self.before.copy_from_slice(&self.volts);
        self.rested = true;
        true
    }

    /// Solves the devices with nothing moving: their voltages are
    /// `fixed` and `moved` times their currents. The supplies are
    /// brought up from nothing, a part at a time, each answer the start
    /// of the next. This is done when a model is loaded, and may take
    /// what it needs.
    fn at_rest(&mut self, fixed: &[f64], moved: &[f64]) -> bool {
        let p = self.ports;
        let (mut share, mut by) = (0.0_f64, 0.125_f64);
        let mut volts = vec![0.0; p];
        while share < 1.0 {
            let next = (share + by).min(1.0);
            let mut answer = volts.clone();
            let found = (|| {
                for _ in 0..200 {
                    self.currents_at(&answer);
                    let mut worst = 0.0_f64;
                    for i in 0..p {
                        let mut wrong = answer[i] - next * fixed[i];
                        for j in 0..p {
                            wrong -= moved[i * p + j] * self.amps[j];
                        }
                        self.wrong[i] = -wrong;
                        worst = worst.max(wrong.abs());
                    }
                    if !worst.is_finite() {
                        return false;
                    }
                    if worst <= WITHIN * 1e-2 {
                        return true;
                    }
                    for i in 0..p {
                        for k in 0..p {
                            self.jacobian[i * p + k] = f64::from(u8::from(i == k));
                        }
                    }
                    for (device, one) in self.model.devices.iter().enumerate() {
                        let (o, size) = (self.first[device], one.size());
                        for i in 0..p {
                            for r in 0..size {
                                let moves = moved[i * p + o + r];
                                for c in 0..size {
                                    self.jacobian[i * p + o + c] -=
                                        moves * self.slopes[o * WIDEST + r * size + c];
                                }
                            }
                        }
                    }
                    if !solve_in_place(&mut self.jacobian, &mut self.wrong, p, 1) {
                        return false;
                    }
                    for i in 0..p {
                        self.tried[i] = answer[i] + self.wrong[i];
                    }
                    for (device, one) in self.model.devices.iter().enumerate() {
                        let (o, size) = (self.first[device], one.size());
                        one.limit(&answer[o..o + size], &mut self.tried[o..o + size]);
                    }
                    answer.copy_from_slice(&self.tried);
                }
                false
            })();
            if found {
                volts = answer;
                share = next;
                by = (by * 2.0).min(0.25);
            } else {
                by /= 4.0;
                if by < 1e-7 {
                    return false;
                }
            }
        }
        self.currents_at(&volts);
        self.volts.copy_from_slice(&volts);
        true
    }

    /// Every junction holding what it holds at its voltage, and nothing
    /// changing.
    fn still(&mut self) {
        self.flow.fill(0.0);
        self.held_flow.fill(0.0);
        for (device, one) in self.model.devices.iter().enumerate() {
            let (o, size) = (self.first[device], one.size());
            one.charges(
                &self.volts[o..o + size],
                &mut self.charge[o..o + size],
                &mut self.holds[o * WIDEST..o * WIDEST + size * size.max(2)],
                &mut self.memo[o * MEMO..(o + size) * MEMO],
            );
        }
        self.held_charge.copy_from_slice(&self.charge);
    }

    /// A device's currents at its voltages now, and how they change:
    /// what its junctions carry, and what the change of their charges
    /// since the last step takes. A charge between the base and the
    /// collector, or the gate and the drain, comes in at the one and
    /// leaves at the other.
    fn flows(&mut self, device: usize) {
        let one = &self.model.devices[device];
        let (o, size) = (self.first[device], one.size());
        let room = o * WIDEST..o * WIDEST + size * size.max(2);
        if !self.charged[device] {
            one.currents(
                &self.volts[o..o + size],
                &mut self.amps[o..o + size],
                &mut self.slopes[room],
            );
            return;
        }
        one.both(
            &self.volts[o..o + size],
            &mut self.amps[o..o + size],
            &mut self.slopes[room.clone()],
            Some((
                &mut self.charge[o..o + size],
                &mut self.holds[room],
                &mut self.memo[o * MEMO..(o + size) * MEMO],
            )),
        );
        let twice = self.twice;
        for r in o..o + size {
            self.flow[r] = twice * (self.charge[r] - self.held_charge[r]) - self.held_flow[r];
        }
        if size == 1 {
            self.amps[o] += self.flow[o];
            self.slopes[o * WIDEST] += twice * self.holds[o * WIDEST];
        } else {
            self.amps[o] -= self.flow[o + 1];
            self.amps[o + 1] += self.flow[o] + self.flow[o + 1];
            for c in 0..2 {
                let (first, second) = (self.holds[o * WIDEST + c], self.holds[o * WIDEST + 2 + c]);
                self.slopes[o * WIDEST + c] -= twice * second;
                self.slopes[o * WIDEST + 2 + c] += twice * (first + second);
            }
        }
    }

    /// Every device's currents and slopes at some voltages.
    fn currents_at(&mut self, volts: &[f64]) {
        for (device, one) in self.model.devices.iter().enumerate() {
            let (o, size) = (self.first[device], one.size());
            one.currents(
                &volts[o..o + size],
                &mut self.amps[o..o + size],
                &mut self.slopes[o * WIDEST..o * WIDEST + size * size.max(2)],
            );
        }
    }

    /// Works `step` out for where the controls are now.
    fn rebuild(&mut self) {
        if self.current {
            return;
        }
        self.current = true;
        self.rebuilt();
        let (n, p, columns) = (self.model.states, self.ports, self.columns);
        for j in 0..p {
            self.reach[j] = (0..p).fold(0.0_f64, |most, i| {
                most.max(self.step[(n + 1 + i) * columns + n + 2 + j].abs())
            });
        }
        self.twin();
    }

    /// Finds the voltages that follow another's, as the controls stand
    /// now: of devices of one voltage, in one group. The first of such
    /// a set is the one the others follow.
    fn twin(&mut self) {
        self.unlist();
        let (n, columns) = (self.model.states, self.columns);
        let step = &self.step;
        let moves = |i: usize, j: usize| step[(n + 1 + i) * columns + n + 2 + j];
        self.twins.fill(ALONE);
        if self.each {
            return;
        }
        for group in &self.members {
            for (at, d) in group.iter().enumerate() {
                if self.owner[*d].1 != 1 {
                    continue;
                }
                for b in &group[..at] {
                    if self.owner[*b].1 != 1 || self.twins[*b].of != NONE {
                        continue;
                    }
                    // How many times the other: by the current that
                    // does the most to the other.
                    let others = || group.iter().filter(|j| *j != d && *j != b);
                    let (mut most, mut times) = (0.0_f64, 0.0);
                    for j in others() {
                        let here = moves(*b, *j).abs();
                        if here > most {
                            (most, times) = (here, moves(*d, *j) / moves(*b, *j));
                        }
                    }
                    let largest = others().fold(0.0_f64, |most, j| most.max(moves(*d, *j).abs()));
                    if !(times.is_finite() && largest.is_finite())
                        || others().any(|j| {
                            (moves(*d, *j) - times * moves(*b, *j)).abs() > TWINNED * largest
                        })
                    {
                        continue;
                    }
                    self.twins[*d] = Twin {
                        of: *b,
                        times,
                        other: moves(*d, *b) - times * moves(*b, *b),
                        own: moves(*d, *d) - times * moves(*b, *d),
                    };
                    break;
                }
            }
        }
    }

    fn rebuilt(&mut self) {
        let v = self.model.variables;
        let width = self.columns;
        if v == 0 {
            return;
        }
        for (control, position) in self.model.controls.iter().zip(&self.now) {
            control.law.ohms_at(*position, &mut self.ohms);
        }
        for index in 0..v {
            self.change[index] = 1.0 / self.ohms[index] - self.model.nominal[index];
        }
        // (1 + change * between) y = change * right
        for row in 0..v {
            for column in 0..v {
                self.square[row * v + column] = f64::from(u8::from(row == column))
                    + self.change[row] * self.model.between[row * v + column];
            }
            for column in 0..width {
                self.side[row * width + column] =
                    self.change[row] * self.model.right[row * width + column];
            }
        }
        if !solve_in_place(&mut self.square, &mut self.side, v, width)
            || self.side.iter().any(|x| !x.is_finite())
        {
            self.refused = self.refused.saturating_add(1);
            return;
        }
        // step = whole - left * y
        for row in 0..self.rows {
            for column in 0..width {
                let mut sum = self.model.whole[row * width + column];
                for k in 0..v {
                    sum -= self.model.left[row * v + k] * self.side[k * width + column];
                }
                self.step[row * width + column] = sum;
            }
        }
    }

    /// Moves each control towards where it is going, by what `steps`
    /// steps allow.
    fn follow(&mut self, steps: usize) {
        #[allow(clippy::cast_precision_loss)]
        let share = 1.0 - (-(steps as f64) / (SMOOTHING * self.model.stepped())).exp();
        for (index, control) in self.model.controls.iter().enumerate() {
            let (now, target) = (self.now[index], self.target[index]);
            if now.to_bits() == target.to_bits() {
                continue;
            }
            let next = if control.law.smooth() && (target - now).abs() > 1e-5 {
                now + (target - now) * share
            } else {
                target
            };
            self.now[index] = next;
            self.current = false;
        }
        self.rebuild();
    }

    /// Solves one group of devices for this step: their voltages are
    /// what the linear part gives them, and what their own currents and
    /// those of the groups before do to that. How many steps it took,
    /// or `None` when it had no answer within the cap, and the group
    /// keeps its last.
    fn solve(&mut self, block: usize) -> Option<u32> {
        // The group's lists are taken out while it is solved, and put
        // back: nothing is allocated for that.
        let members = core::mem::take(&mut self.members[block]);
        let devices = core::mem::take(&mut self.model.blocks[block]);
        let taken = match self.lists.take() {
            Some(mut lists) => {
                let taken = self
                    .solve_of(&members, &devices, &mut lists, block, 0.0)
                    .or_else(|| self.solve_in_parts(&members, &devices, &mut lists, block));
                self.lists = Some(lists);
                taken
            }
            None => None,
        };
        self.members[block] = members;
        self.model.blocks[block] = devices;
        taken
    }

    /// A step the solver had no answer for, taken again from the last
    /// answer and then in parts. What it was begun from is where the
    /// voltages were heading, which after a jump is nowhere near; and
    /// from the last answer itself a jump can still be further than
    /// the solver finds its way: a transistor stacked on another, both
    /// off, has a node between them that next to nothing holds, and
    /// a straight line through that can send it a million volts off
    /// and bring it round to where it was.
    ///
    /// In parts: with F the equations of this step and v the last
    /// answer, which is wrong by F(v) now, `F(x) = (1 - part) F(v)` is
    /// solved for a part of the way at a time, each from the one
    /// before. At no part of the way the last answer solves it, and at
    /// the whole way it is this step's equations and no others. A part
    /// that has no answer is halved, down to one in [`PARTS`]; only the
    /// answer at the whole way is kept as a step's answer is. `None`
    /// where that is not reached, and the group keeps its last.
    fn solve_in_parts(
        &mut self,
        members: &[usize],
        devices: &[usize],
        lists: &mut Lists,
        block: usize,
    ) -> Option<u32> {
        let (n, columns, p) = (self.model.states, self.columns, self.ports);
        let mut spent = CAP;
        if let Some(taken) = self.solve_of(members, devices, lists, block, 0.0) {
            return Some(spent + taken);
        }
        spent += CAP;
        for device in devices {
            self.flows(*device);
        }
        for i in members {
            let from = (n + 1 + i) * columns + n + 2;
            let by = &self.step[from..from + p];
            self.rest[*i] = self.volts[*i] - self.line[n + 1 + i] - dot(by, &self.amps);
            self.part[*i] = self.volts[*i];
        }
        if members.iter().any(|i| !self.rest[*i].is_finite()) {
            self.keep_last(members);
            return None;
        }
        let (mut done, mut by) = (0.0, 0.5);
        loop {
            let to = if done + by > 1.0 - 0.5 / PARTS {
                1.0
            } else {
                done + by
            };
            // Each part from the one before, and not from where the
            // parts were heading.
            for i in members {
                self.volts[*i] = self.part[*i];
                self.before[*i] = self.part[*i];
            }
            if let Some(taken) = self.solve_of(members, devices, lists, block, 1.0 - to) {
                spent += taken;
                if to >= 1.0 {
                    return Some(spent);
                }
                for i in members {
                    self.part[*i] = self.volts[*i];
                }
                (done, by) = (to, 2.0 * by);
            } else {
                spent += CAP;
                by /= 2.0;
                if by < 1.0 / PARTS {
                    for i in members {
                        self.before[*i] = self.volts[*i];
                    }
                    return None;
                }
            }
        }
    }

    /// Solves a group's equations for this step, or with `back` of what
    /// its last answer is wrong by taken off them
    /// ([`Self::solve_in_parts`]), which is no step's answer and is
    /// kept as none.
    fn solve_of(
        &mut self,
        members: &[usize],
        devices: &[usize],
        lists: &mut Lists,
        block: usize,
        back: f64,
    ) -> Option<u32> {
        let (n, columns, p) = (self.model.states, self.columns, self.ports);
        // What moves a voltage: a row of the step, each current's share.
        let moves = |step: &[f64], i: usize| -> core::ops::Range<usize> {
            let from = (n + 1 + i) * columns + n + 2;
            debug_assert!(from + p <= step.len());
            from..from + p
        };
        // A current of a later group is the last step's while this one
        // is solved: it is nothing to these voltages, or the compiler
        // would have put it in this group.
        // Begun from where the voltages are heading, as far as their
        // junctions allow.
        for i in members {
            self.tried[*i] = 2.0 * self.volts[*i] - self.before[*i];
            self.before[*i] = self.volts[*i];
        }
        for device in devices {
            let (o, width) = self.spans[*device];
            self.model.devices[*device]
                .guess(&self.volts[o..o + width], &mut self.tried[o..o + width]);
            self.volts[o..o + width].copy_from_slice(&self.tried[o..o + width]);
        }
        let mut taken = 0;
        loop {
            for device in devices {
                self.flows(*device);
            }
            let mut worst = 0.0_f64;
            for i in members {
                let by = &self.step[moves(&self.step, *i)];
                let mut wrong = self.volts[*i] - self.line[n + 1 + i] - dot(by, &self.amps);
                if back > 0.0 {
                    wrong -= back * self.rest[*i];
                }
                self.wrong[*i] = -wrong;
                worst = worst.max(wrong.abs());
            }
            let found = worst <= WITHIN;
            if !found && (taken == CAP || !worst.is_finite()) {
                self.keep_last(members);
                return None;
            }
            if !found {
                if !self.newton(devices, lists, block) {
                    self.keep_last(members);
                    return None;
                }
                let mut longest = 0.0_f64;
                for i in members {
                    self.tried[*i] = self.volts[*i] + self.wrong[*i];
                    longest = longest.max(self.wrong[*i].abs());
                }
                taken += 1;
                if longest > SHORT {
                    for device in devices {
                        let (o, width) = self.spans[*device];
                        self.model.devices[*device]
                            .limit(&self.volts[o..o + width], &mut self.tried[o..o + width]);
                        self.volts[o..o + width].copy_from_slice(&self.tried[o..o + width]);
                    }
                    continue;
                }
                // The last step, and the currents and the charges
                // along their slopes.
                for device in devices {
                    let (o, width) = self.spans[*device];
                    for r in 0..width {
                        let (mut more, mut held) = (0.0, 0.0);
                        for c in 0..width {
                            let by = self.tried[o + c] - self.volts[o + c];
                            more += self.slopes[o * WIDEST + r * width + c] * by;
                            held += self.holds[o * WIDEST + r * width + c] * by;
                        }
                        self.amps[o + r] += more;
                        if self.charged[*device] {
                            self.charge[o + r] += held;
                            self.flow[o + r] += self.twice * held;
                        }
                    }
                    self.volts[o..o + width].copy_from_slice(&self.tried[o..o + width]);
                }
            }
            if back > 0.0 {
                return Some(taken);
            }
            for i in members {
                self.held_volts[*i] = self.volts[*i];
                self.held_amps[*i] = self.amps[*i];
                self.held_charge[*i] = self.charge[*i];
                self.held_flow[*i] = self.flow[*i];
            }
            return Some(taken);
        }
    }

    /// A step of Newton's method for a group, from what each of its
    /// voltages is wrong by (`wrong`), which it leaves as each one's
    /// step. False where the equations have no answer.
    fn newton(&mut self, devices: &[usize], lists: &mut Lists, block: usize) -> bool {
        let (n, columns, p) = (self.model.states, self.columns, self.ports);
        let moves = |step: &[f64], i: usize| -> core::ops::Range<usize> {
            let from = (n + 1 + i) * columns + n + 2;
            debug_assert!(from + p <= step.len());
            from..from + p
        };
        // The devices whose currents follow their voltages enough to
        // matter are solved together; the voltages of the others
        // follow from those.
        let Group {
            volts: v,
            devices: d,
            made,
            ..
        } = lists.groups[block];
        let mut same = made && !self.afresh;
        for (device, woke) in devices.iter().zip(&mut lists.woke[d..d + devices.len()]) {
            let (o, width) = self.spans[*device];
            let wakes = if width == 1 {
                self.slopes[o * WIDEST].abs() * self.reach[o] > ASLEEP
            } else if width == 2 {
                let (top, low) = (self.reach[o], self.reach[o + 1]);
                let slopes = &self.slopes[o * WIDEST..o * WIDEST + 4];
                slopes[0].abs() * top > ASLEEP
                    || slopes[1].abs() * top > ASLEEP
                    || slopes[2].abs() * low > ASLEEP
                    || slopes[3].abs() * low > ASLEEP
            } else {
                let slopes = &self.slopes[o * WIDEST..o * WIDEST + width * width];
                (0..width).any(|r| {
                    (0..width).any(|c| slopes[r * width + c].abs() * self.reach[o + r] > ASLEEP)
                })
            };
            same &= wakes == *woke;
            *woke = wakes;
        }
        // The same devices awake as when the lists were made: the
        // lists are the same, and are not made again.
        if !same {
            self.list(devices, lists, block);
        }
        let group = lists.groups[block];
        let lists = Listed {
            awake: &lists.awake[v..v + group.awake],
            asleep: &lists.asleep[v..v + group.asleep],
            woken: &lists.woken[d..d + group.woken],
            kept: &lists.kept[v..v + group.kept],
            kept_at: &lists.kept_at[v..v + group.kept],
            follows: &lists.follows[v..v + group.follows],
        };
        // 1 - K S, S being each device's own slopes: a column, or two
        // side by side.
        let size = lists.awake.len();
        // Solved for fewer where some follow others; and for each
        // where that has no answer, as where none does.
        if lists.kept.len() == size || !self.solve_fewer(&lists) {
            for (row, i) in lists.awake.iter().enumerate() {
                let by = &self.step[moves(&self.step, *i)];
                let line = &mut self.jacobian[row * size..(row + 1) * size];
                fill(line, by, lists.woken, &self.slopes);
                line[row] += 1.0;
                self.moved[row] = self.wrong[*i];
            }
            if !solve_one(&mut self.jacobian, &mut self.moved, size) {
                return false;
            }
        }
        for i in lists.asleep {
            let by = &self.step[moves(&self.step, *i)];
            self.wrong[*i] += carried(by, lists.woken, &self.slopes, &self.moved);
        }
        for (row, i) in lists.awake.iter().enumerate() {
            self.wrong[*i] = self.moved[row];
        }
        true
    }

    /// The step of the voltages that are awake, into `moved`, where
    /// some of them follow others: with d the step of one that follows,
    /// b that of the one it follows, w what each is wrong by, s each
    /// one's slope and K what the currents do to the voltages,
    ///
    /// ```text
    /// b = w_b + K_b S (all the steps)
    /// d = w_d + times (K_b S (all the steps)) + other s_b b + own s_d d
    /// ```
    ///
    /// so `d = (w_d - times w_b + (times + other s_b) b) / (1 - own s_d)`,
    /// and the equations are solved for the rest alone, that put in for
    /// d. It is the same equations with fewer unknowns, and not others.
    /// False where they have no answer.
    fn solve_fewer(&mut self, lists: &Listed) -> bool {
        let (n, columns, p) = (self.model.states, self.columns, self.ports);
        let (size, few) = (lists.awake.len(), lists.kept.len());
        // For each that follows: what it is with the other at rest, in
        // `moved`, and how many times the other's step in `across`.
        for &(at, i, _) in lists.follows {
            let twin = self.twins[i];
            let under = 1.0 - twin.own * self.slopes[i * WIDEST];
            if under.abs() < 1e-9 || !under.is_finite() {
                return false;
            }
            self.moved[at] = (self.wrong[i] - twin.times * self.wrong[twin.of]) / under;
            self.across[at] = (twin.times + twin.other * self.slopes[twin.of * WIDEST]) / under;
        }
        let (line, moved, across) = (
            &mut self.jacobian[..size],
            &self.moved[..size],
            &self.across[..size],
        );
        for (row, (i, own)) in lists.kept.iter().zip(lists.kept_at).enumerate() {
            let from = (n + 1 + i) * columns + n + 2;
            let by = &self.step[from..from + p];
            fill(line, by, lists.woken, &self.slopes);
            line[*own] += 1.0;
            let mut right = self.wrong[*i];
            for &(at, _, of) in lists.follows {
                right -= line[at] * moved[at];
                line[of] += line[at] * across[at];
            }
            let into = &mut self.fewer[row * few..(row + 1) * few];
            for (to, at) in into.iter_mut().zip(lists.kept_at) {
                *to = line[*at];
            }
            self.right[row] = right;
        }
        if !solve_one(&mut self.fewer, &mut self.right, few) {
            return false;
        }
        // Each one's step where it stands among those awake: those
        // solved for first, which the ones that follow are worked out
        // from. None that is followed follows another, so none of the
        // first is written over by the second.
        for (at, right) in lists.kept_at.iter().zip(&self.right) {
            self.jacobian[*at] = *right;
        }
        for &(at, _, of) in lists.follows {
            self.jacobian[at] = self.moved[at] + self.across[at] * self.jacobian[of];
        }
        self.moved[..size].copy_from_slice(&self.jacobian[..size]);
        true
    }

    /// Makes a group's lists of the devices that are awake now
    /// (`woke`): the voltages in the equations and out of them, where
    /// each stands among those in, which are solved for, and which
    /// follow another that is in.
    fn list(&mut self, devices: &[usize], lists: &mut Lists, block: usize) {
        let Group {
            volts: v,
            devices: d,
            ..
        } = lists.groups[block];
        let (mut awake, mut asleep, mut woken) = (0, 0, 0);
        for (device, wakes) in devices.iter().zip(&lists.woke[d..d + devices.len()]) {
            let (o, width) = self.spans[*device];
            if *wakes {
                for (c, port) in (o..o + width).enumerate() {
                    self.column[port] = awake + c;
                    lists.awake[v + awake + c] = port;
                }
                awake += width;
                lists.woken[d + woken] = (o, width);
                woken += 1;
            } else {
                self.column[o..o + width].fill(NONE);
                for port in o..o + width {
                    lists.asleep[v + asleep] = port;
                    asleep += 1;
                }
            }
        }
        // The voltages that are awake and follow no other that is:
        // those are solved for.
        let (mut kept, mut follows) = (0, 0);
        for at in 0..awake {
            let i = lists.awake[v + at];
            let of = self.twins[i].of;
            if of == NONE || self.column[of] == NONE {
                lists.kept[v + kept] = i;
                lists.kept_at[v + kept] = at;
                kept += 1;
            } else {
                lists.follows[v + follows] = (at, i, self.column[of]);
                follows += 1;
            }
        }
        lists.groups[block] = Group {
            volts: v,
            devices: d,
            made: true,
            awake,
            asleep,
            woken,
            kept,
            follows,
        };
    }

    /// A group the solver has no answer for keeps its last.
    fn keep_last(&mut self, members: &[usize]) {
        for i in members {
            self.volts[*i] = self.held_volts[*i];
            self.amps[*i] = self.held_amps[*i];
        }
    }

    /// Where the device a voltage belongs to begins.
    fn first_of(&self, port: usize) -> usize {
        self.owner[port].0
    }

    /// How many voltages the device a voltage belongs to has.
    fn width_of(&self, port: usize) -> usize {
        self.owner[port].1
    }

    /// One step of the model: a sample in, a sample out.
    fn tick(&mut self, x: f64) -> f64 {
        let (n, p, columns) = (self.model.states, self.ports, self.columns);
        for (line, out) in self.step.chunks_exact(columns).zip(&mut self.line) {
            *out = line[n] * x + line[n + 1] + dot(&line[..n], &self.state);
        }
        if p > 0 {
            let (mut most, mut held) = (0, false);
            for block in 0..self.members.len() {
                match self.solve(block) {
                    Some(taken) => most = most.max(taken),
                    None => {
                        most = CAP;
                        held = true;
                    }
                }
            }
            self.solved.steps += 1;
            self.solved.iterations += u64::from(most);
            self.solved.worst = self.solved.worst.max(most);
            self.solved.held += u64::from(held);
            for (line, out) in self.step.chunks_exact(columns).zip(&mut self.line[..=n]) {
                *out += dot(&line[n + 2..], &self.amps);
            }
        }
        self.state.copy_from_slice(&self.line[..n]);
        self.line[n]
    }

    /// A sample at one of the rates between the sound's and the
    /// model's: `level` halves have been gone through.
    fn through(&mut self, level: usize, x: f64) -> f64 {
        if level == self.halves.len() {
            return self.tick(x);
        }
        let (first, second) = self.halves[level].up(x);
        let first = self.through(level + 1, first);
        let second = self.through(level + 1, second);
        self.halves[level].down(first, second)
    }

    /// Plays: one sample out for each sample in. The shorter of the two
    /// says how many.
    pub fn process(&mut self, input: &[f64], output: &mut [f64]) {
        let count = input.len().min(output.len());
        let over = self.model.over;
        let most = (BLOCK / over).max(1);
        let mut done = 0;
        while done < count {
            let block = (count - done).min(most);
            self.follow(block * over);
            for at in done..done + block {
                output[at] = self.through(0, input[at]);
            }
            for state in &mut self.state {
                if state.abs() < NOTHING {
                    *state = 0.0;
                }
            }
            done += block;
        }
    }

    /// How much a small disturbance of the model grows in a step, as
    /// the controls stand and about where its devices are now: at most
    /// one for a model that settles, and more for one that does not,
    /// which no circuit that is at rest is. It is the model's own
    /// arithmetic taken many steps on, with nothing played.
    pub fn grows(&self) -> f64 {
        let Some((step, size, width)) = self.about() else {
            return f64::INFINITY;
        };
        // A start that is no multiple of anything in particular.
        let mut at: Vec<f64> = (0..size)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let i = i as f64;
                (0.7 + 1.3 * i).sin() + 0.1
            })
            .collect();
        let mut next = vec![0.0; size];
        let mut grown = 0.0;
        for round in 0..2 * GROWN_OVER {
            for (row, to) in next.iter_mut().enumerate() {
                *to = dot(&step[row * width..row * width + size], &at);
            }
            let norm = next.iter().map(|x| x * x).sum::<f64>().sqrt();
            if !norm.is_finite() {
                return f64::INFINITY;
            }
            if norm == 0.0 {
                return 0.0;
            }
            for (to, from) in at.iter_mut().zip(&next) {
                *to = from / norm;
            }
            // The first half is for what dies away to do so.
            if round >= GROWN_OVER {
                grown += norm.ln();
            }
        }
        #[allow(clippy::cast_precision_loss)]
        (grown / GROWN_OVER as f64).exp()
    }

    /// The model for a small change about where its devices are: each
    /// row what the state and the input give of the next state, and in
    /// the last of the output; how many states that is, and how wide a
    /// row.
    #[allow(clippy::too_many_lines)]
    fn about(&self) -> Option<(Vec<f64>, usize, usize)> {
        let (n, p, columns) = (self.model.states, self.ports, self.columns);
        // For a small change a junction's charge is a capacitor's, and
        // what was at each a step ago is one more state: `w`, twice
        // what the junction's capacitance takes of its voltages less
        // what it took a step before. The state is then the circuit's
        // and those, and the columns the state's and the input's.
        let (size, width) = (n + p, n + p + 1);
        let mut step = vec![0.0; (size + 1) * width];
        // Where a row of the circuit's lies in that: its state, the
        // output last.
        let place = |row: usize| if row == n { size } else { row };
        for row in 0..=n {
            let line = &self.step[row * columns..(row + 1) * columns];
            let to = &mut step[place(row) * width..(place(row) + 1) * width];
            to[..n].copy_from_slice(&line[..n]);
            to[size] = line[n];
        }
        if p > 0 {
            let mut slopes = vec![0.0; p * WIDEST];
            let mut holds = vec![0.0; p * WIDEST];
            let (mut amps, mut charge) = (vec![0.0; p], vec![0.0; p]);
            // Which junction's charge comes into which current.
            let mut into = vec![0.0; p * p];
            for (device, one) in self.model.devices.iter().enumerate() {
                let (o, size) = (self.first[device], one.size());
                let room = o * WIDEST..o * WIDEST + size * size.max(2);
                one.currents(
                    &self.volts[o..o + size],
                    &mut amps[o..o + size],
                    &mut slopes[room.clone()],
                );
                if !self.charged[device] {
                    continue;
                }
                one.charges(
                    &self.volts[o..o + size],
                    &mut charge[o..o + size],
                    &mut holds[room],
                    &mut [0.0; WIDEST * MEMO],
                );
                if size == 1 {
                    into[o * p + o] = 1.0;
                    slopes[o * WIDEST] += self.twice * holds[o * WIDEST];
                } else {
                    into[o * p + o + 1] = -1.0;
                    into[(o + 1) * p + o] = 1.0;
                    into[(o + 1) * p + o + 1] = 1.0;
                    for c in 0..2 {
                        let (first, second) = (holds[o * WIDEST + c], holds[o * WIDEST + 2 + c]);
                        slopes[o * WIDEST + c] -= self.twice * second;
                        slopes[o * WIDEST + 2 + c] += self.twice * (first + second);
                    }
                }
            }
            // (1 - K D) dv = P dz - K M w, the currents being D dv - M w.
            let mut system = vec![0.0; p * p];
            let mut by = vec![0.0; p * width];
            for i in 0..p {
                let row = &self.step[(n + 1 + i) * columns..(n + 2 + i) * columns];
                by[i * width..i * width + n].copy_from_slice(&row[..n]);
                by[i * width + size] = row[n];
                for q in 0..p {
                    by[i * width + n + q] = -(0..p)
                        .map(|j| row[n + 2 + j] * into[j * p + q])
                        .sum::<f64>();
                }
                for k in 0..p {
                    let o = self.first_of(k);
                    let mut sum = f64::from(u8::from(i == k));
                    let wide = self.width_of(k);
                    for r in 0..wide {
                        sum -= row[n + 2 + o + r] * slopes[o * WIDEST + r * wide + (k - o)];
                    }
                    system[i * p + k] = sum;
                }
            }
            if !solve_in_place(&mut system, &mut by, p, width) {
                return None;
            }
            // The currents, from the state and the input.
            let mut currents = vec![0.0; p * width];
            for j in 0..p {
                let o = self.first_of(j);
                let wide = self.width_of(j);
                for c in 0..wide {
                    let slope = slopes[o * WIDEST + (j - o) * wide + c];
                    for column in 0..width {
                        currents[j * width + column] += slope * by[(o + c) * width + column];
                    }
                }
                for q in 0..p {
                    currents[j * width + n + q] -= into[j * p + q];
                }
            }
            for row in 0..=n {
                for j in 0..p {
                    let moves = self.step[row * columns + n + 2 + j];
                    if moves != 0.0 {
                        for column in 0..width {
                            step[place(row) * width + column] +=
                                moves * currents[j * width + column];
                        }
                    }
                }
            }
            // w' = 2 k C dv - w.
            for q in 0..p {
                let o = self.first_of(q);
                let line = n + q;
                step[line * width + n + q] -= 1.0;
                let wide = self.width_of(q);
                for c in 0..wide {
                    let hold = 2.0 * self.twice * holds[o * WIDEST + (q - o) * wide + c];
                    for column in 0..width {
                        step[line * width + column] += hold * by[(o + c) * width + column];
                    }
                }
            }
        }
        Some((step, size, width))
    }

    /// What the model does to a small sine of a frequency, as the
    /// controls stand and about where its devices are now: how many
    /// times larger it comes out, and how much later in its cycle, in
    /// radians, the filters of oversampling counted in the first and
    /// not in the second. It is the model's own arithmetic, with nothing
    /// played.
    pub fn response(&self, frequency: f64) -> (f64, f64) {
        let Some((step, size, width)) = self.about() else {
            return (f64::NAN, f64::NAN);
        };
        let angle = core::f64::consts::TAU * frequency / self.model.stepped();
        let (zr, zi) = (angle.cos(), angle.sin());
        // (z - A) s = b in real numbers: twice the size.
        let n = size;
        let size = 2 * n;
        let mut system = vec![0.0; size * size];
        let mut right = vec![0.0; size];
        for row in 0..n {
            for column in 0..n {
                let a = step[row * width + column];
                let one = f64::from(u8::from(row == column));
                system[row * size + column] = zr * one - a;
                system[row * size + n + column] = -zi * one;
                system[(n + row) * size + column] = zi * one;
                system[(n + row) * size + n + column] = zr * one - a;
            }
            right[row] = step[row * width + n];
        }
        if !solve_in_place(&mut system, &mut right, size, 1) {
            return (f64::NAN, f64::NAN);
        }
        // The state after a sample is A times the state before it plus
        // b times the input, and the output is from the state before:
        // so the output is c (z - A)^-1 b + d times the input.
        let line = &step[n * width..(n + 1) * width];
        let (mut re, mut im) = (line[n], 0.0);
        for column in 0..n {
            re += line[column] * right[column];
            im += line[column] * right[n + column];
        }
        let filters: f64 = self
            .halves
            .iter()
            .map(|half| half.gain(frequency / self.model.rate))
            .product();
        (re.hypot(im) * filters, im.atan2(re))
    }
}
