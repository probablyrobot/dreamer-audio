//! A compiled circuit: numbers only, and the same bytes for the same
//! circuit. It is what is sent to whatever plays it.

/// How a potentiometer's wiper travels with its rotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taper {
    Linear,
    Logarithmic,
    ReverseLogarithmic,
}

/// How a control's position becomes the resistances of the elements it
/// is made of. An element is named by its place among the model's
/// variable resistances.
#[derive(Debug, Clone, PartialEq)]
pub enum Law {
    /// A potentiometer's track in two parts, from pin 1 to the wiper
    /// (`lo`) and from the wiper to pin 3 (`hi`). The position is its
    /// rotation, 0 to 1; `end` is the least either part is, in ohms,
    /// and `base` what a logarithmic track is the logarithm to.
    Pot {
        lo: usize,
        hi: usize,
        ohms: f64,
        taper: Taper,
        end: f64,
        base: f64,
    },
    /// A switch: each contact is closed at one position and open at the
    /// others. The position is a whole number from 0.
    Switch {
        contacts: Vec<(usize, usize)>,
        positions: usize,
        closed: f64,
        open: f64,
    },
}

impl Law {
    /// How far along its track a wiper is, from pin 1.
    pub fn travel(turn: f64, taper: Taper, base: f64) -> f64 {
        let log = |turn: f64| (base.powf(turn) - 1.0) / (base - 1.0);
        match taper {
            Taper::Linear => turn,
            Taper::Logarithmic => log(turn),
            Taper::ReverseLogarithmic => 1.0 - log(1.0 - turn),
        }
    }

    /// Writes the ohms of each of its elements at a position.
    pub fn ohms_at(&self, position: f64, ohms_of: &mut [f64]) {
        match self {
            Self::Pot {
                lo,
                hi,
                ohms,
                taper,
                end,
                base,
            } => {
                let along = Self::travel(position.clamp(0.0, 1.0), *taper, *base);
                ohms_of[*lo] = along * ohms + end;
                ohms_of[*hi] = (1.0 - along) * ohms + end;
            }
            Self::Switch {
                contacts,
                positions,
                closed,
                open,
            } => {
                let last = positions.saturating_sub(1);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let at = (position.max(0.0).round() as usize).min(last);
                for (element, closed_at) in contacts {
                    ohms_of[*element] = if *closed_at == at { *closed } else { *open };
                }
            }
        }
    }

    /// Whether a change of position is to be followed gradually.
    pub fn smooth(&self) -> bool {
        matches!(self, Self::Pot { .. })
    }
}

/// Something of the circuit that can be turned or thrown while it plays.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    /// The component's reference.
    pub name: String,
    pub law: Law,
    /// Where it stood when the circuit was compiled.
    pub at: f64,
}

/// A circuit as the runtime plays it. With `n` states and `v` variable
/// resistances: the state and the output of the next sample are
/// `step` times the state, the input and a one, `step` being
/// `whole - left * w * right`, where `w` is worked out from where the
/// controls stand (see [`crate::runtime`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Compiled {
    /// Samples a second it was compiled for.
    pub rate: f64,
    /// How many states: one for each capacitor and inductor.
    pub states: usize,
    /// How many variable resistances.
    pub variables: usize,
    /// `states + 1` rows of `states + 2`: with every variable resistance
    /// at its nominal value.
    pub whole: Vec<f64>,
    /// `states + 1` rows of `variables`.
    pub left: Vec<f64>,
    /// `variables` rows of `states + 2`.
    pub right: Vec<f64>,
    /// `variables` rows of `variables`: what the variable resistances
    /// see of each other through the rest of the circuit.
    pub between: Vec<f64>,
    /// The conductance each variable resistance has in `whole`.
    pub nominal: Vec<f64>,
    pub controls: Vec<Control>,
}

const MAGIC: &[u8; 8] = b"DLIVE\x001\n";
/// A model is small; one that says it is larger than this is not read.
const MOST: usize = 4096;

impl Compiled {
    /// The model as bytes, the same for the same model on any computer.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        let count = |out: &mut Vec<u8>, n: usize| {
            out.extend_from_slice(&u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes());
        };
        let number = |out: &mut Vec<u8>, x: f64| out.extend_from_slice(&x.to_le_bytes());
        number(&mut out, self.rate);
        count(&mut out, self.states);
        count(&mut out, self.variables);
        for list in [
            &self.whole,
            &self.left,
            &self.right,
            &self.between,
            &self.nominal,
        ] {
            for x in list {
                number(&mut out, *x);
            }
        }
        count(&mut out, self.controls.len());
        for control in &self.controls {
            count(&mut out, control.name.len());
            out.extend_from_slice(control.name.as_bytes());
            number(&mut out, control.at);
            match &control.law {
                Law::Pot {
                    lo,
                    hi,
                    ohms,
                    taper,
                    end,
                    base,
                } => {
                    out.push(0);
                    count(&mut out, *lo);
                    count(&mut out, *hi);
                    number(&mut out, *ohms);
                    out.push(match taper {
                        Taper::Linear => 0,
                        Taper::Logarithmic => 1,
                        Taper::ReverseLogarithmic => 2,
                    });
                    number(&mut out, *end);
                    number(&mut out, *base);
                }
                Law::Switch {
                    contacts,
                    positions,
                    closed,
                    open,
                } => {
                    out.push(1);
                    count(&mut out, *positions);
                    number(&mut out, *closed);
                    number(&mut out, *open);
                    count(&mut out, contacts.len());
                    for (element, at) in contacts {
                        count(&mut out, *element);
                        count(&mut out, *at);
                    }
                }
            }
        }
        out
    }

    /// Reads a model back. What is not exactly one is refused: a size
    /// that does not fit its numbers, an element that is not there, a
    /// number that is not finite, bytes left over.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, &'static str> {
        struct Reader<'a>(&'a [u8]);
        impl Reader<'_> {
            fn take(&mut self, n: usize) -> Result<&[u8], &'static str> {
                if self.0.len() < n {
                    return Err("the model ends too soon");
                }
                let (head, tail) = self.0.split_at(n);
                self.0 = tail;
                Ok(head)
            }
            fn count(&mut self) -> Result<usize, &'static str> {
                let bytes: [u8; 4] = self.take(4)?.try_into().map_err(|_| "a count")?;
                let n = u32::from_le_bytes(bytes) as usize;
                if n > MOST {
                    return Err("the model says it is larger than a model is");
                }
                Ok(n)
            }
            fn number(&mut self) -> Result<f64, &'static str> {
                let bytes: [u8; 8] = self.take(8)?.try_into().map_err(|_| "a number")?;
                let x = f64::from_le_bytes(bytes);
                if !x.is_finite() {
                    return Err("the model holds a number that is not finite");
                }
                Ok(x)
            }
            fn numbers(&mut self, n: usize) -> Result<Vec<f64>, &'static str> {
                (0..n).map(|_| self.number()).collect()
            }
        }
        let mut reader = Reader(bytes);
        if reader.take(MAGIC.len())? != MAGIC {
            return Err("these bytes are not a compiled circuit of this version");
        }
        let rate = reader.number()?;
        if rate < 1.0 {
            return Err("the model has no rate");
        }
        let states = reader.count()?;
        let variables = reader.count()?;
        if (states + 2) * (states + 1) > MOST * 64 {
            return Err("the model says it is larger than a model is");
        }
        let whole = reader.numbers((states + 1) * (states + 2))?;
        let left = reader.numbers((states + 1) * variables)?;
        let right = reader.numbers(variables * (states + 2))?;
        let between = reader.numbers(variables * variables)?;
        let nominal = reader.numbers(variables)?;
        let mut controls = Vec::new();
        for _ in 0..reader.count()? {
            let length = reader.count()?;
            let name = core::str::from_utf8(reader.take(length)?)
                .map_err(|_| "a control's name is not text")?
                .to_owned();
            let at = reader.number()?;
            let element = |n: usize| {
                if n < variables {
                    Ok(n)
                } else {
                    Err("a control names an element the model has not")
                }
            };
            let law = match reader.take(1)?[0] {
                0 => {
                    let lo = element(reader.count()?)?;
                    let hi = element(reader.count()?)?;
                    let ohms = reader.number()?;
                    let taper = match reader.take(1)?[0] {
                        0 => Taper::Linear,
                        1 => Taper::Logarithmic,
                        2 => Taper::ReverseLogarithmic,
                        _ => return Err("a taper the model does not know"),
                    };
                    let end = reader.number()?;
                    let base = reader.number()?;
                    if ohms <= 0.0 || end <= 0.0 || base <= 1.0 {
                        return Err("a potentiometer with no resistance");
                    }
                    Law::Pot {
                        lo,
                        hi,
                        ohms,
                        taper,
                        end,
                        base,
                    }
                }
                1 => {
                    let positions = reader.count()?;
                    let closed = reader.number()?;
                    let open = reader.number()?;
                    if closed <= 0.0 || open <= 0.0 {
                        return Err("a switch with no resistance");
                    }
                    let mut contacts = Vec::new();
                    for _ in 0..reader.count()? {
                        contacts.push((element(reader.count()?)?, reader.count()?));
                    }
                    Law::Switch {
                        contacts,
                        positions,
                        closed,
                        open,
                    }
                }
                _ => return Err("a control of a kind the model does not know"),
            };
            controls.push(Control { name, law, at });
        }
        if !reader.0.is_empty() {
            return Err("there are bytes after the model");
        }
        if nominal.iter().any(|g| *g <= 0.0) {
            return Err("a variable resistance with no nominal value");
        }
        Ok(Self {
            rate,
            states,
            variables,
            whole,
            left,
            right,
            between,
            nominal,
            controls,
        })
    }
}
