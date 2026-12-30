//! The parts that bend a signal: a diode, a bipolar transistor, a
//! junction field-effect transistor. Each is its equations as SPICE
//! writes them for a `.model` card, at 27 degrees: from the voltages
//! across its junctions, the currents through it and how they change.
//!
//! A junction also holds charge, more the further forward it is, and a
//! device's charges are here beside its currents: the runtime takes the
//! change of a charge over a step as one more current, so a
//! capacitance that changes with the signal is solved for with the
//! rest. A device's series resistances are ordinary resistors of the
//! circuit, put there by the compiler ([`Part`]).

use crate::deck::Card;
use crate::written::Written;

/// The thermal voltage at 27 degrees Celsius, in volts.
pub const VT: f64 = 1.380_649e-23 * 300.15 / 1.602_176_634e-19;
/// The conductance SPICE puts across every junction, in siemens.
pub const GMIN: f64 = 1e-12;

/// A diode's junction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Diode {
    /// Saturation current, in amperes.
    pub is: f64,
    /// Emission coefficient times the thermal voltage.
    pub nvt: f64,
    /// The reverse voltage it breaks down at, as SPICE adjusts it to the
    /// current given for it; nothing where it has none.
    pub bv: f64,
    /// The junction's capacitance at no voltage, its potential and its
    /// grading, and the time its carriers are in transit.
    pub cjo: f64,
    pub vj: f64,
    pub m: f64,
    pub tt: f64,
    /// A conductance taken out of its current, in siemens, because the
    /// circuit's linear part has it across the junction instead
    /// ([`HELD`]): the two together are the diode and nothing more.
    /// Nothing where the linear part holds its nodes without.
    pub shunt: f64,
}

/// The conductance a junction is split by where a node is held by
/// junctions only, as between two diodes in series, or between a
/// transistor and one stacked on it: the engine solves the linear part
/// of a circuit by itself, and such a node has nothing linear on it.
/// This much is written across each junction there (a diode's; a
/// transistor's from its base to its emitter and to its collector, or
/// from its gate to its source and to its drain) and taken out of the
/// device's own currents, so that the circuit is the same circuit and
/// the linear part can be solved. The figure is
/// ours and changes no answer but by rounding: a megohm, which is
/// neither lost beside a junction that conducts nor so slight that the
/// node is all but free.
pub const HELD: f64 = 1e-6;

/// A bipolar transistor's two junctions, as Gummel and Poon have them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bipolar {
    /// 1 for an NPN and -1 for a PNP.
    pub sign: f64,
    pub is: f64,
    pub bf: f64,
    pub br: f64,
    pub nfvt: f64,
    pub nrvt: f64,
    /// The leakage of the base-emitter junction, and its emission
    /// coefficient times the thermal voltage.
    pub ise: f64,
    pub nevt: f64,
    pub isc: f64,
    pub ncvt: f64,
    /// One over each Early voltage and each knee current: nothing where
    /// the card gives none.
    pub ivaf: f64,
    pub ivar: f64,
    pub iikf: f64,
    pub iikr: f64,
    /// Each junction's capacitance at no voltage, its potential and its
    /// grading, and the transit time each way.
    pub cje: f64,
    pub vje: f64,
    pub mje: f64,
    pub cjc: f64,
    pub vjc: f64,
    pub mjc: f64,
    pub tf: f64,
    pub tr: f64,
    /// A conductance taken out of each junction's current, in siemens,
    /// because the circuit's linear part has it across the junction
    /// instead ([`HELD`]). Nothing where the linear part holds its
    /// nodes without.
    pub shunt: f64,
}

/// A junction field-effect transistor, as Shichman and Hodges have it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jfet {
    /// 1 for an N-channel and -1 for a P-channel.
    pub sign: f64,
    pub vto: f64,
    pub beta: f64,
    pub lambda: f64,
    /// The gate junctions' saturation current.
    pub is: f64,
    /// The gate's capacitance to the source and to the drain at no
    /// voltage, and the junctions' potential.
    pub cgs: f64,
    pub cgd: f64,
    pub pb: f64,
    /// A conductance taken out of each gate junction's current, as a
    /// bipolar transistor's is ([`Bipolar::shunt`]).
    pub shunt: f64,
}

/// A device of a compiled model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Device {
    Diode(Diode),
    Bipolar(Bipolar),
    Jfet(Jfet),
    /// A current that an expression of voltages sets.
    Behaved(Written),
}

/// The most voltages a device is asked at.
pub const WIDEST: usize = crate::written::READS;

/// `exp`, going on as a straight line past where it would be too large
/// to work with: its value and its slope.
fn grown(x: f64) -> (f64, f64) {
    const MOST: f64 = 80.0;
    if x > MOST {
        let top = MOST.exp();
        (top * (1.0 + x - MOST), top)
    } else {
        let value = x.exp();
        (value, value)
    }
}

/// The current of a junction of saturation current `is` at a voltage,
/// and its conductance there.
fn junction(is: f64, nvt: f64, v: f64) -> (f64, f64) {
    if is == 0.0 {
        return (GMIN * v, GMIN);
    }
    let (grown, slope) = grown(v / nvt);
    (is * (grown - 1.0) + GMIN * v, is * slope / nvt + GMIN)
}

/// The least of what it carries a junction is taken to in one step
/// down of the solver.
const LEAST: f64 = 0.02;

/// SPICE's limit on how far a junction's voltage may go in one step of
/// the solver, so that the exponential is not asked for what it cannot
/// give.
fn limited(new: f64, old: f64, nvt: f64, is: f64, falls: bool) -> f64 {
    // Coming down from above, in a step of the solver: a straight line
    // through an exponential reaches no further down than the thermal
    // voltage, however much less the junction is asked to carry, and a
    // junction that is to stop conducting was a step for each thermal
    // voltage it stood above that, more steps than the solver takes. It
    // is taken to the voltage at which it carries what was asked, as
    // SPICE's limit below takes it going up; asked for next to nothing,
    // or less than nothing, to where it carries a fiftieth, and no lower
    // than no voltage at all in one step. Where the step ends changes
    // how many are taken, not what is found.
    if falls && old > 0.0 && new > 0.0 && new < old {
        let share = 1.0 + (new - old) / nvt;
        if share < 0.5 {
            return (old + nvt * share.max(LEAST).ln()).max(0.0);
        }
    }
    if (new - old).abs() <= 2.0 * nvt {
        return new;
    }
    let critical = nvt * (nvt / (core::f64::consts::SQRT_2 * is)).ln();
    if new > critical {
        let held = if old > 0.0 {
            let by = 1.0 + (new - old) / nvt;
            if by > 0.0 {
                old + nvt * by.ln()
            } else {
                critical
            }
        } else {
            nvt * (new / nvt).ln()
        };
        // From under the knee to past it: to the knee at the least,
        // where the curve bends most, and not towards it a logarithm at
        // a time. A junction that conducts at two volts was sixteen
        // steps getting there from none, and the solver stops at
        // sixteen.
        if old < critical {
            held.max(critical)
        } else {
            held
        }
    } else {
        new
    }
}

/// How far from where a power was last worked out in full its series
/// is used, as a share: the series is then right to three parts in a
/// hundred million.
const NEAR: f64 = 0.04;

/// What is remembered of a junction between two askings, four numbers:
/// where `1 - v / potential` to the power of less the grading was last
/// worked out in full and what it came to, and the two constants of the
/// straight line. All nothing to begin with.
pub const MEMO: usize = 4;

/// The charge a junction holds at a voltage and its capacitance there,
/// as SPICE has them: from its capacitance at no voltage, its potential
/// and its grading. Past half its potential forward, the capacitance
/// goes on as a straight line.
///
/// A power is the dearest thing a device asks for, and a junction is
/// asked again and again a little further on: so near where one was
/// last worked out it is that one times the first terms of its series.
fn depletion(zero: f64, v: f64, potential: f64, grading: f64, memo: &mut [f64]) -> (f64, f64) {
    /// Where the straight line begins, as a share of the potential.
    const FC: f64 = 0.5;
    if zero <= 0.0 {
        return (0.0, 0.0);
    }
    // A square root where the power is a half, as a JFET's is.
    let power = |x: f64, to: f64| {
        if (to - 0.5).abs() < 1e-12 {
            x.sqrt()
        } else {
            x.powf(to)
        }
    };
    if v < FC * potential {
        let from = 1.0 - v / potential;
        let off = from / memo[0] - 1.0;
        let by = if off.abs() < NEAR {
            let m = grading;
            memo[1]
                * (1.0
                    - m * off
                        * (1.0
                            - (m + 1.0) / 2.0
                                * off
                                * (1.0 - (m + 2.0) / 3.0 * off * (1.0 - (m + 3.0) / 4.0 * off))))
        } else {
            let by = 1.0 / power(from, grading);
            memo[0] = from;
            memo[1] = by;
            by
        };
        (
            potential * zero * (1.0 - from * by) / (1.0 - grading),
            zero * by,
        )
    } else {
        if memo[3] == 0.0 {
            memo[2] = potential * (1.0 - power(1.0 - FC, 1.0 - grading)) / (1.0 - grading);
            memo[3] = power(1.0 - FC, 1.0 + grading);
        }
        let (f1, f2) = (memo[2], memo[3]);
        let f3 = 1.0 - FC * (1.0 + grading);
        let knee = FC * potential;
        (
            zero * f1
                + zero / f2
                    * (f3 * (v - knee) + grading / (2.0 * potential) * (v * v - knee * knee)),
            zero / f2 * (f3 + grading * v / potential),
        )
    }
}

impl Diode {
    /// Its current without what the linear part carries for it.
    fn current(&self, v: f64) -> (f64, f64) {
        let (amps, slope) = self.whole(v);
        (amps - self.shunt * v, slope - self.shunt)
    }

    fn whole(&self, v: f64) -> (f64, f64) {
        if v >= -3.0 * self.nvt {
            junction(self.is, self.nvt, v)
        } else if self.bv <= 0.0 || v >= -self.bv {
            let by = 3.0 * self.nvt / (v * core::f64::consts::E);
            let cube = by * by * by;
            (
                -self.is * (1.0 + cube) + GMIN * v,
                self.is * 3.0 * cube / v + GMIN,
            )
        } else {
            let (grown, slope) = grown(-(self.bv + v) / self.nvt);
            (
                -self.is * grown + GMIN * v,
                self.is * slope / self.nvt + GMIN,
            )
        }
    }
}

impl Bipolar {
    /// The base charge, by which the Early effect and high injection
    /// divide the current through, and its change with each voltage.
    fn base_charge(
        &self,
        vbe: f64,
        vbc: f64,
        forward: f64,
        gf: f64,
        reverse: f64,
        gr: f64,
    ) -> (f64, f64, f64) {
        let q1 = 1.0 / (1.0 - vbc * self.ivaf - vbe * self.ivar).max(1e-3);
        let q2 = forward * self.iikf + reverse * self.iikr;
        let root = (1.0 + 4.0 * q2).max(0.0).sqrt();
        let qb = q1 * (1.0 + root) / 2.0;
        let slope_of = |early: f64, knee: f64| {
            q1 * q1 * early * (1.0 + root) / 2.0 + if root > 0.0 { q1 * knee / root } else { 0.0 }
        };
        (
            qb,
            slope_of(self.ivar, gf * self.iikf),
            slope_of(self.ivaf, gr * self.iikr),
        )
    }
}

impl Device {
    /// How many voltages it is asked at, which is how many currents it
    /// gives.
    pub fn size(&self) -> usize {
        match self {
            Self::Diode(_) => 1,
            Self::Bipolar(_) | Self::Jfet(_) => 2,
            Self::Behaved(written) => written.reads(),
        }
    }

    /// Its currents at its voltages, and each current's change with each
    /// voltage, a row for a current.
    ///
    /// A diode: the voltage from anode to cathode, and the current that
    /// way. A bipolar transistor: base to emitter and base to collector
    /// (as an NPN counts them), then the current into its collector and
    /// into its base. A JFET: gate to source and gate to drain, then the
    /// current into its drain and into its gate. A current that an
    /// expression sets: the voltages it reads, then that current first
    /// and nothing for the rest.
    pub fn currents(&self, v: &[f64], i: &mut [f64], slopes: &mut [f64]) {
        self.both(v, i, slopes, None);
    }

    /// The charge each of its junctions holds at its voltages, in
    /// coulombs, and each charge's change with each voltage, a row for a
    /// charge. The junctions are the ones its voltages are across, in
    /// their order. `memo` is [`MEMO`] numbers for each of them, kept
    /// from one asking to the next, or nothing.
    pub fn charges(&self, v: &[f64], q: &mut [f64], holds: &mut [f64], memo: &mut [f64]) {
        let (mut i, mut slopes) = ([0.0; WIDEST], [0.0; WIDEST * WIDEST]);
        self.both(v, &mut i, &mut slopes, Some((q, holds, memo)));
    }

    /// Its currents and, where they are asked for, its charges: the two
    /// share what is dear to work out.
    #[allow(clippy::type_complexity)]
    pub fn both(
        &self,
        v: &[f64],
        i: &mut [f64],
        slopes: &mut [f64],
        held: Option<(&mut [f64], &mut [f64], &mut [f64])>,
    ) {
        match self {
            Self::Diode(diode) => {
                let (current, slope) = diode.current(v[0]);
                i[0] = current;
                slopes[0] = slope;
                if let Some((q, holds, memo)) = held {
                    let (kept, capacitance) =
                        depletion(diode.cjo, v[0], diode.vj, diode.m, &mut memo[..MEMO]);
                    // The carriers in transit are of the whole current,
                    // with what the linear part carries of it.
                    q[0] = kept + diode.tt * (current + diode.shunt * v[0]);
                    holds[0] = capacitance + diode.tt * (slope + diode.shunt);
                }
            }
            Self::Bipolar(q) => {
                let (vbe, vbc) = (v[0], v[1]);
                let (whole_f, whole_gf) = junction(q.is, q.nfvt, vbe);
                let (whole_r, whole_gr) = junction(q.is, q.nrvt, vbc);
                // The leakages carry the junctions' least conductance;
                // the transport currents are without it.
                let (forward, gf) = (whole_f - GMIN * vbe, whole_gf - GMIN);
                let (reverse, gr) = (whole_r - GMIN * vbc, whole_gr - GMIN);
                let (leak_e, ge) = junction(q.ise, q.nevt, vbe);
                let (leak_c, gc) = junction(q.isc, q.ncvt, vbc);
                let (qb, qb_e, qb_c) = q.base_charge(vbe, vbc, forward, gf, reverse, gr);
                let through = (forward - reverse) / qb;
                i[0] = through - reverse / q.br - leak_c;
                i[1] = forward / q.bf + leak_e + reverse / q.br + leak_c;
                slopes[0] = gf / qb - through / qb * qb_e;
                slopes[1] = -gr / qb - through / qb * qb_c - gr / q.br - gc;
                slopes[2] = gf / q.bf + ge;
                slopes[3] = gr / q.br + gc;
                // Without what the linear part carries across each
                // junction: out of the base both ways, and into the
                // collector the one way.
                i[0] += q.shunt * vbc;
                i[1] -= q.shunt * (vbe + vbc);
                slopes[1] += q.shunt;
                slopes[2] -= q.shunt;
                slopes[3] -= q.shunt;
                if let Some((held, holds, memo)) = held {
                    let (memo_e, memo_c) = memo.split_at_mut(MEMO);
                    let (kept_e, cap_e) = depletion(q.cje, vbe, q.vje, q.mje, memo_e);
                    let (kept_c, cap_c) = depletion(q.cjc, vbc, q.vjc, q.mjc, &mut memo_c[..MEMO]);
                    held[0] = kept_e;
                    held[1] = kept_c + q.tr * whole_r;
                    holds[0] = cap_e;
                    holds[1] = 0.0;
                    holds[2] = 0.0;
                    holds[3] = cap_c + q.tr * whole_gr;
                    // The charge in transit forward: what the current
                    // through carries, while the junction is forward.
                    if q.tf > 0.0 && vbe > 0.0 {
                        held[0] += q.tf * whole_f / qb;
                        holds[0] += q.tf * (whole_gf - whole_f / qb * qb_e) / qb;
                        holds[1] -= q.tf * whole_f / (qb * qb) * qb_c;
                    }
                }
            }
            Self::Jfet(j) => {
                let (vgs, vgd) = (v[0], v[1]);
                let (gate_s, ggs) = junction(j.is, VT, vgs);
                let (gate_d, ggd) = junction(j.is, VT, vgd);
                // The channel, from whichever end is the drain now: its
                // current, and its change with the voltage that drives
                // it and with the voltage along it.
                let channel = |drive: f64, along: f64| -> (f64, f64, f64) {
                    let over = drive - j.vto;
                    if over <= 0.0 {
                        return (0.0, 0.0, 0.0);
                    }
                    let beta = j.beta * (1.0 + j.lambda * along);
                    if over <= along {
                        (
                            beta * over * over,
                            2.0 * beta * over,
                            j.lambda * j.beta * over * over,
                        )
                    } else {
                        (
                            beta * along * (2.0 * over - along),
                            2.0 * beta * along,
                            2.0 * beta * (over - along)
                                + j.lambda * j.beta * along * (2.0 * over - along),
                        )
                    }
                };
                let vds = vgs - vgd;
                let (drain, by_s, by_d) = if vds >= 0.0 {
                    let (current, gm, gds) = channel(vgs, vds);
                    (current, gm + gds, -gds)
                } else {
                    let (current, gm, gds) = channel(vgd, -vds);
                    (-current, gds, -(gm + gds))
                };
                i[0] = drain - gate_d;
                i[1] = gate_s + gate_d;
                slopes[0] = by_s;
                slopes[1] = by_d - ggd;
                slopes[2] = ggs;
                slopes[3] = ggd;
                // Without what the linear part carries across each
                // gate junction.
                i[0] += j.shunt * vgd;
                i[1] -= j.shunt * (vgs + vgd);
                slopes[1] += j.shunt;
                slopes[2] -= j.shunt;
                slopes[3] -= j.shunt;
                if let Some((held, holds, memo)) = held {
                    let (memo_s, memo_d) = memo.split_at_mut(MEMO);
                    let (kept_s, cap_s) = depletion(j.cgs, vgs, j.pb, 0.5, memo_s);
                    let (kept_d, cap_d) = depletion(j.cgd, vgd, j.pb, 0.5, &mut memo_d[..MEMO]);
                    held[0] = kept_s;
                    held[1] = kept_d;
                    holds[0] = cap_s;
                    holds[1] = 0.0;
                    holds[2] = 0.0;
                    holds[3] = cap_d;
                }
            }
            Self::Behaved(written) => {
                let reads = written.reads();
                i[..reads].fill(0.0);
                slopes[..reads * reads].fill(0.0);
                i[0] = written.at(v, slopes);
                if let Some((held, holds, _)) = held {
                    held[..reads].fill(0.0);
                    holds[..reads * reads].fill(0.0);
                }
            }
        }
    }

    /// Whether any of its junctions holds charge.
    pub fn charged(&self) -> bool {
        match self {
            Self::Behaved(_) => false,
            Self::Diode(d) => d.cjo > 0.0 || d.tt > 0.0,
            Self::Bipolar(t) => t.cje > 0.0 || t.cjc > 0.0 || t.tf > 0.0 || t.tr > 0.0,
            Self::Jfet(j) => j.cgs > 0.0 || j.cgd > 0.0,
        }
    }

    /// Holds a step of the solver to what its junctions allow: `new` is
    /// where the solver would go from `old`, and is changed. A current
    /// set by an expression that levels off either side of one voltage
    /// (`tanh`, `atan`) is not let across that voltage in one step: it
    /// is put at it, from where the solver finds its way on either
    /// side. Without that a stage that runs out of current inside a
    /// loop is stepped over from one side to the other for ever.
    pub fn limit(&self, old: &[f64], new: &mut [f64]) {
        self.limit_of(old, new, true);
    }

    /// The same for a first guess, which is no step of the solver: it
    /// is where the voltages were heading, and is held only as far as
    /// SPICE holds a step.
    pub fn guess(&self, old: &[f64], new: &mut [f64]) {
        self.limit_of(old, new, false);
    }

    fn limit_of(&self, old: &[f64], new: &mut [f64], falls: bool) {
        match self {
            Self::Diode(diode) => {
                new[0] = limited(new[0], old[0], diode.nvt, diode.is, falls);
                if diode.bv > 0.0 && new[0] < -diode.bv {
                    // Past its breakdown it is a junction the other way.
                    let past = limited(
                        -(new[0] + diode.bv),
                        -(old[0] + diode.bv),
                        diode.nvt,
                        diode.is,
                        falls,
                    );
                    new[0] = -(past + diode.bv);
                }
            }
            Self::Bipolar(q) => {
                new[0] = limited(new[0], old[0], q.nfvt, q.is, falls);
                new[1] = limited(new[1], old[1], q.nrvt, q.is, falls);
            }
            Self::Jfet(j) => {
                new[0] = limited(new[0], old[0], VT, j.is, falls);
                new[1] = limited(new[1], old[1], VT, j.is, falls);
            }
            Self::Behaved(written) => {
                if let Some((which, turn)) = written.turn()
                    && (old[which] - turn) * (new[which] - turn) < 0.0
                {
                    new[which] = turn;
                }
            }
        }
    }

    /// Its numbers, in the order [`Self::of_numbers`] reads them.
    pub fn numbers(&self) -> (u8, Vec<f64>) {
        match self {
            Self::Diode(d) => (0, vec![d.is, d.nvt, d.bv, d.cjo, d.vj, d.m, d.tt, d.shunt]),
            Self::Bipolar(q) => (
                1,
                vec![
                    q.sign, q.is, q.bf, q.br, q.nfvt, q.nrvt, q.ise, q.nevt, q.isc, q.ncvt, q.ivaf,
                    q.ivar, q.iikf, q.iikr, q.cje, q.vje, q.mje, q.cjc, q.vjc, q.mjc, q.tf, q.tr,
                    q.shunt,
                ],
            ),
            Self::Jfet(j) => (
                2,
                vec![
                    j.sign, j.vto, j.beta, j.lambda, j.is, j.cgs, j.cgd, j.pb, j.shunt,
                ],
            ),
            Self::Behaved(written) => (3, written.numbers()),
        }
    }

    /// How many numbers a device of a kind is written as.
    pub fn count(kind: u8) -> Option<usize> {
        match kind {
            0 => Some(8),
            1 => Some(23),
            2 => Some(9),
            3 => Some(Written::COUNT),
            _ => None,
        }
    }

    /// A device from its numbers. `None` for ones no device has: a
    /// current that is not positive, a sign that is neither, a junction
    /// with no potential.
    pub fn of_numbers(kind: u8, n: &[f64]) -> Option<Self> {
        let positive = |x: f64| x > 0.0;
        let sign = |x: f64| x == 1.0 || x == -1.0;
        // A junction's capacitance, potential and grading.
        let held = |c: f64, v: f64, m: f64| c >= 0.0 && v > 0.0 && (0.0..1.0).contains(&m);
        match (kind, n) {
            (0, &[is, nvt, bv, cjo, vj, m, tt, shunt])
                if positive(is)
                    && positive(nvt)
                    && bv >= 0.0
                    && held(cjo, vj, m)
                    && tt >= 0.0
                    && shunt >= 0.0 =>
            {
                Some(Self::Diode(Diode {
                    is,
                    nvt,
                    bv,
                    cjo,
                    vj,
                    m,
                    tt,
                    shunt,
                }))
            }
            (1, n) if n.len() == 23 => {
                let q = Bipolar {
                    sign: n[0],
                    is: n[1],
                    bf: n[2],
                    br: n[3],
                    nfvt: n[4],
                    nrvt: n[5],
                    ise: n[6],
                    nevt: n[7],
                    isc: n[8],
                    ncvt: n[9],
                    ivaf: n[10],
                    ivar: n[11],
                    iikf: n[12],
                    iikr: n[13],
                    cje: n[14],
                    vje: n[15],
                    mje: n[16],
                    cjc: n[17],
                    vjc: n[18],
                    mjc: n[19],
                    tf: n[20],
                    tr: n[21],
                    shunt: n[22],
                };
                (sign(q.sign)
                    && [q.is, q.bf, q.br, q.nfvt, q.nrvt, q.nevt, q.ncvt]
                        .iter()
                        .all(|x| positive(*x))
                    && [
                        q.ise, q.isc, q.ivaf, q.ivar, q.iikf, q.iikr, q.tf, q.tr, q.shunt,
                    ]
                    .iter()
                    .all(|x| *x >= 0.0)
                    && held(q.cje, q.vje, q.mje)
                    && held(q.cjc, q.vjc, q.mjc))
                .then_some(Self::Bipolar(q))
            }
            (2, &[s, vto, beta, lambda, is, cgs, cgd, pb, shunt])
                if sign(s)
                    && positive(beta)
                    && positive(is)
                    && lambda >= 0.0
                    && held(cgs, pb, 0.5)
                    && cgd >= 0.0
                    && shunt >= 0.0 =>
            {
                Some(Self::Jfet(Jfet {
                    sign: s,
                    vto,
                    beta,
                    lambda,
                    is,
                    cgs,
                    cgd,
                    pb,
                    shunt,
                }))
            }
            (3, n) => Written::of_numbers(n).map(Self::Behaved),
            _ => None,
        }
    }
}

/// A device as the compiler places it: what plays, and the resistance
/// in series with each of its pins.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub device: Device,
    /// Ohms in series with each pin, in the order the netlist gives
    /// its nodes; nothing where the card gives none.
    pub series: [f64; 3],
}

impl Part {
    /// A device of a `.model` card: `letter` is the element's, `d`, `q`
    /// or `j`. What the card is not is said.
    pub fn of(letter: char, name: &str, card: &Card) -> Result<Self, String> {
        let get = |key: &str, usual: f64| card.get(key, usual);
        let one_over = |key: &str| match card.parameters.get(key) {
            Some(x) if *x > 0.0 => 1.0 / x,
            _ => 0.0,
        };
        let wrong = |what: &str| {
            Err(format!(
                "{name} is {what}, and its model is a `{}`",
                card.kind
            ))
        };
        let (device, series) = match (letter, card.kind.as_str()) {
            ('d', "d") => {
                let is = get("is", 1e-14);
                let nvt = get("n", 1.0) * VT;
                // The breakdown voltage as SPICE adjusts it, so that
                // the current given for it flows at it.
                let bv = match card.parameters.get("bv") {
                    Some(bv) if *bv > 0.0 && is > 0.0 && nvt > 0.0 => {
                        let ibv = get("ibv", 1e-3);
                        if ibv < is * bv / nvt {
                            *bv
                        } else {
                            let mut adjusted = bv - nvt * (1.0 + ibv / is).ln();
                            for _ in 0..25 {
                                adjusted = bv - nvt * (ibv / is + 1.0 - adjusted / nvt).ln();
                            }
                            adjusted
                        }
                    }
                    _ => 0.0,
                };
                (
                    Device::Diode(Diode {
                        is,
                        nvt,
                        bv,
                        cjo: get("cjo", get("cj0", 0.0)),
                        vj: get("vj", 1.0),
                        m: get("m", 0.5),
                        tt: get("tt", 0.0),
                        shunt: 0.0,
                    }),
                    [get("rs", 0.0), 0.0, 0.0],
                )
            }
            ('d', _) => return wrong("a diode"),
            ('q', kind @ ("npn" | "pnp")) => (
                Device::Bipolar(Bipolar {
                    sign: if kind == "npn" { 1.0 } else { -1.0 },
                    is: get("is", 1e-16),
                    bf: get("bf", 100.0),
                    br: get("br", 1.0),
                    nfvt: get("nf", 1.0) * VT,
                    nrvt: get("nr", 1.0) * VT,
                    ise: get("ise", 0.0),
                    nevt: get("ne", 1.5) * VT,
                    isc: get("isc", 0.0),
                    ncvt: get("nc", 2.0) * VT,
                    ivaf: one_over("vaf"),
                    ivar: one_over("var"),
                    iikf: one_over("ikf"),
                    iikr: one_over("ikr"),
                    cje: get("cje", 0.0),
                    vje: get("vje", 0.75),
                    mje: get("mje", 0.33),
                    cjc: get("cjc", 0.0),
                    vjc: get("vjc", 0.75),
                    mjc: get("mjc", 0.33),
                    tf: get("tf", 0.0),
                    tr: get("tr", 0.0),
                    shunt: 0.0,
                }),
                [get("rc", 0.0), get("rb", 0.0), get("re", 0.0)],
            ),
            ('q', _) => return wrong("a bipolar transistor"),
            ('j', kind @ ("njf" | "pjf")) => (
                Device::Jfet(Jfet {
                    sign: if kind == "njf" { 1.0 } else { -1.0 },
                    vto: get("vto", -2.0),
                    beta: get("beta", 1e-4),
                    lambda: get("lambda", 0.0),
                    is: get("is", 1e-14),
                    cgs: get("cgs", 0.0),
                    cgd: get("cgd", 0.0),
                    pb: get("pb", 1.0),
                    shunt: 0.0,
                }),
                [get("rd", 0.0), 0.0, get("rs", 0.0)],
            ),
            ('j', _) => return wrong("a JFET"),
            _ => return wrong("a device"),
        };
        let (kind, numbers) = device.numbers();
        if Device::of_numbers(kind, &numbers).is_none()
            || series
                .iter()
                .any(|ohms| !(*ohms >= 0.0 && ohms.is_finite()))
        {
            return Err(format!(
                "{name}'s model has a figure no device has: a current, a gain, a resistance or \
                 a capacitance that cannot be"
            ));
        }
        Ok(Self { device, series })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(kind: &str, parameters: &[(&str, f64)]) -> Card {
        Card {
            kind: kind.to_owned(),
            parameters: parameters
                .iter()
                .map(|(key, value)| ((*key).to_owned(), *value))
                .collect(),
        }
    }

    /// Each slope a device gives is the change of its current, taken by
    /// a small step either side.
    #[test]
    fn the_slopes_are_the_currents_changes() {
        let devices = [
            Part::of(
                'd',
                "d1",
                &card("d", &[("is", 2.5e-9), ("n", 1.75), ("bv", 5.1)]),
            )
            .unwrap(),
            Part::of(
                'q',
                "q1",
                &card(
                    "npn",
                    &[
                        ("is", 2e-14),
                        ("bf", 450.0),
                        ("br", 6.0),
                        ("vaf", 100.0),
                        ("var", 30.0),
                        ("ikf", 0.1),
                        ("ise", 5e-14),
                        ("ne", 1.5),
                    ],
                ),
            )
            .unwrap(),
            Part::of(
                'j',
                "j1",
                &card("njf", &[("vto", -1.5), ("beta", 1.33e-3), ("lambda", 5e-3)]),
            )
            .unwrap(),
        ];
        let places: [&[[f64; 2]]; 3] = [
            &[[0.6, 0.0], [-1.0, 0.0], [-5.2, 0.0], [0.0, 0.0]],
            &[[0.65, -4.0], [0.7, 0.6], [-2.0, 0.5], [0.0, 0.0]],
            &[
                [-0.5, -5.0],
                [-0.2, -0.4],
                [-3.0, -6.0],
                [-4.0, -0.5],
                [0.3, 0.2],
            ],
        ];
        for (part, places) in devices.iter().zip(places) {
            let size = part.device.size();
            for place in places {
                let mut slopes = [0.0; 4];
                let mut at = [0.0; 2];
                part.device.currents(&place[..size], &mut at, &mut slopes);
                for column in 0..size {
                    let step = 1e-7;
                    let (mut up, mut down) = (*place, *place);
                    up[column] += step;
                    down[column] -= step;
                    let (mut above, mut below, mut unused) = ([0.0; 2], [0.0; 2], [0.0; 4]);
                    part.device.currents(&up[..size], &mut above, &mut unused);
                    part.device.currents(&down[..size], &mut below, &mut unused);
                    for row in 0..size {
                        let measured = (above[row] - below[row]) / (2.0 * step);
                        let given = slopes[row * size + column];
                        assert!(
                            (measured - given).abs()
                                <= 1e-5 * given.abs().max(measured.abs()) + 1e-11,
                            "{:?} at {place:?}: current {row} by voltage {column} is \
                             {given}, and measured {measured}",
                            part.device
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_card_of_another_kind_is_refused() {
        let wrong = Part::of('q', "q1", &card("d", &[])).unwrap_err();
        assert!(wrong.contains("a bipolar transistor"), "{wrong}");
        let none = Part::of('d', "d1", &card("d", &[("is", -1.0)])).unwrap_err();
        assert!(none.contains("no device has"), "{none}");
    }

    /// A junction's capacitance is the change of its charge, and at no
    /// voltage and reverse it is what the card's figures give.
    #[test]
    fn a_junctions_capacitance_is_the_change_of_its_charge() {
        let diode = Part::of(
            'd',
            "d1",
            &card(
                "d",
                &[
                    ("cjo", 4e-12),
                    ("vj", 0.5),
                    ("m", 0.33),
                    ("tt", 6e-9),
                    ("is", 2.5e-9),
                ],
            ),
        )
        .unwrap();
        let transistor = Part::of(
            'q',
            "q1",
            &card(
                "npn",
                &[
                    ("is", 2e-14),
                    ("vaf", 100.0),
                    ("ikf", 0.1),
                    ("cje", 11e-12),
                    ("cjc", 4e-12),
                    ("tf", 450e-12),
                    ("tr", 50e-9),
                ],
            ),
        )
        .unwrap();
        let fet = Part::of('j', "j1", &card("njf", &[("cgs", 5e-12), ("cgd", 3e-12)])).unwrap();
        let places: [&[[f64; 2]]; 3] = [
            &[[0.0, 0.0], [-5.0, 0.0], [0.2, 0.0], [0.4, 0.0], [0.6, 0.0]],
            &[[0.65, -4.0], [0.7, 0.6], [-2.0, 0.5], [0.3, 0.3]],
            &[[-0.5, -5.0], [0.3, 0.6], [0.7, -0.1]],
        ];
        for (part, places) in [diode.clone(), transistor, fet].iter().zip(places) {
            let size = part.device.size();
            for place in places {
                let (mut held, mut slopes) = ([0.0; 2], [0.0; 4]);
                part.device
                    .charges(&place[..size], &mut held, &mut slopes, &mut [0.0; 8]);
                for column in 0..size {
                    let step = 1e-6;
                    let (mut up, mut down) = (*place, *place);
                    up[column] += step;
                    down[column] -= step;
                    let (mut above, mut below, mut unused) = ([0.0; 2], [0.0; 2], [0.0; 4]);
                    part.device
                        .charges(&up[..size], &mut above, &mut unused, &mut [0.0; 8]);
                    part.device
                        .charges(&down[..size], &mut below, &mut unused, &mut [0.0; 8]);
                    for row in 0..size {
                        let measured = (above[row] - below[row]) / (2.0 * step);
                        let given = slopes[row * size + column];
                        assert!(
                            (measured - given).abs()
                                <= 1e-5 * given.abs().max(measured.abs()) + 1e-18,
                            "{:?} at {place:?}: charge {row} by voltage {column} is {given}, \
                             and measured {measured}",
                            part.device
                        );
                    }
                }
            }
        }
        let at = |v: f64| {
            let (mut held, mut slopes) = ([0.0; 2], [0.0; 4]);
            diode
                .device
                .charges(&[v], &mut held, &mut slopes, &mut [0.0; 8]);
            slopes[0]
        };
        // At no voltage: 4 pF, and 6 ns times the junction's conductance
        // there, 2.5 nA over VT.
        assert!((at(0.0) - (4e-12 + 6e-9 * (2.5e-9 / VT + GMIN))).abs() < 1e-18);
        // 5 V reverse: 4 pF over (1 + 5 / 0.5) to the power 0.33.
        assert!(
            (at(-5.0) - 4e-12 / 11.0_f64.powf(0.33)).abs() < 1e-15,
            "{}",
            at(-5.0)
        );
        assert!(at(0.2) > at(0.0));
        assert!(diode.device.charged());
    }

    /// What a junction holds is the same to seven places whether its
    /// power is worked out in full each time or by its series from
    /// where it last was: over a sweep in steps of a millivolt, and
    /// in steps that jump.
    #[test]
    fn a_junctions_series_is_its_power() {
        let diode = Part::of(
            'd',
            "d1",
            &card("d", &[("cjo", 4e-12), ("vj", 0.5), ("m", 0.33)]),
        )
        .unwrap();
        let mut memo = [0.0; 8];
        let mut series = 0;
        for step in [1, 37] {
            for n in (-20_000..300).step_by(step) {
                let v = f64::from(n) * 1e-3;
                let (mut kept, mut holds) = ([0.0; 2], [0.0; 4]);
                let (mut whole, mut exact) = ([0.0; 2], [0.0; 4]);
                let before = memo[0];
                diode.device.charges(&[v], &mut kept, &mut holds, &mut memo);
                series += usize::from(memo[0] == before);
                diode
                    .device
                    .charges(&[v], &mut whole, &mut exact, &mut [0.0; 8]);
                assert!(
                    (kept[0] - whole[0]).abs() <= 1e-7 * whole[0].abs().max(2e-12)
                        && (holds[0] - exact[0]).abs() <= 1e-7 * exact[0],
                    "at {v} V: {} and {}, {} and {}",
                    kept[0],
                    whole[0],
                    holds[0],
                    exact[0]
                );
            }
        }
        // Most of them by the series.
        assert!(series > 19_000, "{series}");
    }
}
