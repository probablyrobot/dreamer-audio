//! The parts that bend a signal: a diode, a bipolar transistor, a
//! junction field-effect transistor. Each is its equations as SPICE
//! writes them for a `.model` card, at 27 degrees: from the voltages
//! across its junctions, the currents through it and how they change.
//!
//! What is here is what plays. Its series resistances and its
//! capacitances are ordinary resistors and capacitors of the circuit,
//! put there by the compiler ([`Part`]); the capacitances are the ones
//! the device has at rest.

use crate::deck::Card;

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
}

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
}

/// A device of a compiled model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Device {
    Diode(Diode),
    Bipolar(Bipolar),
    Jfet(Jfet),
}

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

/// SPICE's limit on how far a junction's voltage may go in one step of
/// the solver, so that the exponential is not asked for what it cannot
/// give.
fn limited(new: f64, old: f64, nvt: f64, is: f64) -> f64 {
    if (new - old).abs() <= 2.0 * nvt {
        return new;
    }
    let critical = nvt * (nvt / (core::f64::consts::SQRT_2 * is)).ln();
    if new > critical {
        if old > 0.0 {
            let by = 1.0 + (new - old) / nvt;
            if by > 0.0 {
                old + nvt * by.ln()
            } else {
                critical
            }
        } else {
            nvt * (new / nvt).ln()
        }
    } else {
        new
    }
}

impl Diode {
    fn current(&self, v: f64) -> (f64, f64) {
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

impl Device {
    /// How many voltages it is asked at, which is how many currents it
    /// gives.
    pub fn size(&self) -> usize {
        match self {
            Self::Diode(_) => 1,
            Self::Bipolar(_) | Self::Jfet(_) => 2,
        }
    }

    /// Its currents at its voltages, and each current's change with each
    /// voltage, a row for a current.
    ///
    /// A diode: the voltage from anode to cathode, and the current that
    /// way. A bipolar transistor: base to emitter and base to collector
    /// (as an NPN counts them), then the current into its collector and
    /// into its base. A JFET: gate to source and gate to drain, then the
    /// current into its drain and into its gate.
    pub fn currents(&self, v: &[f64], i: &mut [f64], slopes: &mut [f64]) {
        match self {
            Self::Diode(diode) => {
                let (current, slope) = diode.current(v[0]);
                i[0] = current;
                slopes[0] = slope;
            }
            Self::Bipolar(q) => {
                let (vbe, vbc) = (v[0], v[1]);
                let (forward, gf) = junction(q.is, q.nfvt, vbe);
                let (reverse, gr) = junction(q.is, q.nrvt, vbc);
                // The leakages carry the junctions' least conductance;
                // the transport currents are without it.
                let (forward, gf) = (forward - GMIN * vbe, gf - GMIN);
                let (reverse, gr) = (reverse - GMIN * vbc, gr - GMIN);
                let (leak_e, ge) = junction(q.ise, q.nevt, vbe);
                let (leak_c, gc) = junction(q.isc, q.ncvt, vbc);
                // The base charge: the Early effect and high injection.
                let q1 = 1.0 / (1.0 - vbc * q.ivaf - vbe * q.ivar).max(1e-3);
                let q2 = forward * q.iikf + reverse * q.iikr;
                let root = (1.0 + 4.0 * q2).max(0.0).sqrt();
                let qb = q1 * (1.0 + root) / 2.0;
                let slope_of = |early: f64, knee: f64| {
                    q1 * q1 * early * (1.0 + root) / 2.0
                        + if root > 0.0 { q1 * knee / root } else { 0.0 }
                };
                let qb_e = slope_of(q.ivar, gf * q.iikf);
                let qb_c = slope_of(q.ivaf, gr * q.iikr);
                let through = (forward - reverse) / qb;
                i[0] = through - reverse / q.br - leak_c;
                i[1] = forward / q.bf + leak_e + reverse / q.br + leak_c;
                slopes[0] = gf / qb - through / qb * qb_e;
                slopes[1] = -gr / qb - through / qb * qb_c - gr / q.br - gc;
                slopes[2] = gf / q.bf + ge;
                slopes[3] = gr / q.br + gc;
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
            }
        }
    }

    /// Holds a step of the solver to what its junctions allow: `new` is
    /// where the solver would go from `old`, and is changed.
    pub fn limit(&self, old: &[f64], new: &mut [f64]) {
        match self {
            Self::Diode(diode) => {
                new[0] = limited(new[0], old[0], diode.nvt, diode.is);
                if diode.bv > 0.0 && new[0] < -diode.bv {
                    // Past its breakdown it is a junction the other way.
                    let past = limited(
                        -(new[0] + diode.bv),
                        -(old[0] + diode.bv),
                        diode.nvt,
                        diode.is,
                    );
                    new[0] = -(past + diode.bv);
                }
            }
            Self::Bipolar(q) => {
                new[0] = limited(new[0], old[0], q.nfvt, q.is);
                new[1] = limited(new[1], old[1], q.nrvt, q.is);
            }
            Self::Jfet(j) => {
                new[0] = limited(new[0], old[0], VT, j.is);
                new[1] = limited(new[1], old[1], VT, j.is);
            }
        }
    }

    /// Its numbers, in the order [`Self::of_numbers`] reads them.
    pub fn numbers(&self) -> (u8, Vec<f64>) {
        match self {
            Self::Diode(d) => (0, vec![d.is, d.nvt, d.bv]),
            Self::Bipolar(q) => (
                1,
                vec![
                    q.sign, q.is, q.bf, q.br, q.nfvt, q.nrvt, q.ise, q.nevt, q.isc, q.ncvt, q.ivaf,
                    q.ivar, q.iikf, q.iikr,
                ],
            ),
            Self::Jfet(j) => (2, vec![j.sign, j.vto, j.beta, j.lambda, j.is]),
        }
    }

    /// How many numbers a device of a kind is written as.
    pub fn count(kind: u8) -> Option<usize> {
        match kind {
            0 => Some(3),
            1 => Some(14),
            2 => Some(5),
            _ => None,
        }
    }

    /// A device from its numbers. `None` for ones no device has: a
    /// current that is not positive, a sign that is neither.
    pub fn of_numbers(kind: u8, n: &[f64]) -> Option<Self> {
        let positive = |x: f64| x > 0.0;
        let sign = |x: f64| x == 1.0 || x == -1.0;
        match (kind, n) {
            (0, [is, nvt, bv]) if positive(*is) && positive(*nvt) && *bv >= 0.0 => {
                Some(Self::Diode(Diode {
                    is: *is,
                    nvt: *nvt,
                    bv: *bv,
                }))
            }
            (
                1,
                [
                    s,
                    is,
                    bf,
                    br,
                    nfvt,
                    nrvt,
                    ise,
                    nevt,
                    isc,
                    ncvt,
                    ivaf,
                    ivar,
                    iikf,
                    iikr,
                ],
            ) if sign(*s)
                && [*is, *bf, *br, *nfvt, *nrvt, *nevt, *ncvt]
                    .iter()
                    .all(|x| positive(*x))
                && [*ise, *isc, *ivaf, *ivar, *iikf, *iikr]
                    .iter()
                    .all(|x| *x >= 0.0) =>
            {
                Some(Self::Bipolar(Bipolar {
                    sign: *s,
                    is: *is,
                    bf: *bf,
                    br: *br,
                    nfvt: *nfvt,
                    nrvt: *nrvt,
                    ise: *ise,
                    nevt: *nevt,
                    isc: *isc,
                    ncvt: *ncvt,
                    ivaf: *ivaf,
                    ivar: *ivar,
                    iikf: *iikf,
                    iikr: *iikr,
                }))
            }
            (2, [s, vto, beta, lambda, is])
                if sign(*s) && positive(*beta) && positive(*is) && *lambda >= 0.0 =>
            {
                Some(Self::Jfet(Jfet {
                    sign: *s,
                    vto: *vto,
                    beta: *beta,
                    lambda: *lambda,
                    is: *is,
                }))
            }
            _ => None,
        }
    }
}

/// The capacitance of a junction at a voltage, as SPICE has it: its
/// value at no voltage, the junction's potential and its grading.
fn depletion(zero: f64, v: f64, potential: f64, grading: f64) -> f64 {
    /// Where the formula for a reverse-biased junction gives way to a
    /// straight line, as a share of the potential.
    const FC: f64 = 0.5;
    if zero <= 0.0 {
        0.0
    } else if v < FC * potential {
        zero * (1.0 - v / potential).powf(-grading)
    } else {
        zero * (1.0 - FC).powf(-(1.0 + grading))
            * (1.0 - FC * (1.0 + grading) + grading * v / potential)
    }
}

/// A device as the compiler places it: what plays, the resistance in
/// series with each of its pins, and what its capacitances are made of.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub device: Device,
    /// Ohms in series with each pin, in the order the netlist gives
    /// its nodes; nothing where the card gives none.
    pub series: [f64; 3],
    card: Card,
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
                    Some(bv) if *bv > 0.0 => {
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
                    Device::Diode(Diode { is, nvt, bv }),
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
                "{name}'s model has a figure no device has: a current, a gain or a resistance \
                 that is not positive"
            ));
        }
        Ok(Self {
            device,
            series,
            card: card.clone(),
        })
    }

    /// Its capacitances with its junctions at some voltages, in farads:
    /// each across the junction of the same place in
    /// [`Device::currents`]. Nothing where the card gives none.
    pub fn capacitances(&self, v: &[f64]) -> [f64; 2] {
        let get = |key: &str, usual: f64| self.card.get(key, usual);
        let at = |n: usize| v.get(n).copied().unwrap_or(0.0);
        let mut slopes = [0.0; 4];
        let mut currents = [0.0; 2];
        let voltages = [at(0), at(1)];
        self.device
            .currents(&voltages[..self.device.size()], &mut currents, &mut slopes);
        match &self.device {
            Device::Diode(_) => [
                depletion(
                    get("cjo", get("cj0", 0.0)),
                    at(0),
                    get("vj", 1.0),
                    get("m", 0.5),
                ) + get("tt", 0.0) * slopes[0].max(0.0),
                0.0,
            ],
            Device::Bipolar(q) => {
                // The charge its carriers hold in transit follows the
                // current each junction sends across.
                let forward = q.is * (at(0) / q.nfvt).min(80.0).exp() / q.nfvt;
                let reverse = q.is * (at(1) / q.nrvt).min(80.0).exp() / q.nrvt;
                [
                    depletion(get("cje", 0.0), at(0), get("vje", 0.75), get("mje", 0.33))
                        + get("tf", 0.0) * forward,
                    depletion(get("cjc", 0.0), at(1), get("vjc", 0.75), get("mjc", 0.33))
                        + get("tr", 0.0) * reverse,
                ]
            }
            Device::Jfet(_) => [
                depletion(get("cgs", 0.0), at(0), get("pb", 1.0), 0.5),
                depletion(get("cgd", 0.0), at(1), get("pb", 1.0), 0.5),
            ],
        }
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

    #[test]
    fn a_junction_holds_more_charge_forward_than_reverse() {
        let part = Part::of(
            'd',
            "d1",
            &card("d", &[("cjo", 4e-12), ("vj", 0.5), ("m", 0.33)]),
        )
        .unwrap();
        let [zero, _] = part.capacitances(&[0.0]);
        let [reverse, _] = part.capacitances(&[-5.0]);
        let [forward, _] = part.capacitances(&[0.2]);
        assert!((zero - 4e-12).abs() < 1e-18, "{zero}");
        // 4 pF over (1 + 5 / 0.5) to the power 0.33.
        let expected = 4e-12 / 11.0_f64.powf(0.33);
        assert!((reverse - expected).abs() < 1e-18, "{reverse}");
        assert!(forward > zero, "{forward}");
    }
}
