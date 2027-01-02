//! A compiled circuit: numbers only, and the same bytes for the same
//! circuit. It is what is sent to whatever plays it.

use crate::device::Device;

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

/// The steps of oversampling a model may be played at.
pub const OVER: [usize; 5] = [1, 2, 4, 8, 16];

/// A circuit as the runtime plays it. With `n` states, `v` variable
/// resistances and devices of `p` voltages and currents between them:
/// the next state, the output and the devices' voltages are `step`
/// times the state, the input, a one and the devices' currents, `step`
/// being `whole - left * w * right`, where `w` is worked out from where
/// the controls stand (see [`crate::runtime`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Compiled {
    /// Samples a second it takes and gives.
    pub rate: f64,
    /// How many steps it makes for each of them: 1, 2, 4, 8 or 16.
    pub over: usize,
    /// How many states: one for each capacitor and inductor.
    pub states: usize,
    /// How many variable resistances.
    pub variables: usize,
    /// The devices, in the order their voltages and currents are in.
    pub devices: Vec<Device>,
    /// The devices in the groups they are solved in, and the order: a
    /// group's voltages depend on its own currents and on those of the
    /// groups before it, and on no later one's.
    pub blocks: Vec<Vec<usize>>,
    /// `states + 1 + p` rows of `states + 2 + p`: with every variable
    /// resistance at its nominal value.
    pub whole: Vec<f64>,
    /// As many rows, of `variables`.
    pub left: Vec<f64>,
    /// `variables` rows of `states + 2 + p`.
    pub right: Vec<f64>,
    /// `variables` rows of `variables`: what the variable resistances
    /// see of each other through the rest of the circuit.
    pub between: Vec<f64>,
    /// The conductance each variable resistance has in `whole`.
    pub nominal: Vec<f64>,
    pub controls: Vec<Control>,
}

const MAGIC: &[u8; 8] = b"DLIVE\x003\n";
/// A model is small; one that says it is larger than this is not read.
const MOST: usize = 4096;
/// The most numbers one of a model's matrices has. Ours: some five
/// hundred states and device voltages together, far past what is
/// played in time.
pub const LARGEST: usize = MOST * 64;
/// The most controls a model is turned by. Ours: what plays keeps a
/// place for each where nothing is allocated.
pub const KNOBS: usize = 64;

impl Compiled {
    /// Whether it is a model that can be handed to what plays, and why
    /// not: said when a circuit is compiled, so that nobody learns it
    /// from an engine that would not take the bytes.
    pub fn fits(&self) -> Result<(), String> {
        if self.rows() * self.columns() > LARGEST
            || self.variables > MOST
            || self.rows() * self.variables > LARGEST
        {
            return Err(format!(
                "the circuit is larger than a live model may be: its {} capacitors and \
                 inductors, the {} voltages its devices are asked at and its {} variable \
                 resistances make matrices of {} by {} numbers and of {} by {}, and a model's \
                 have {LARGEST} at most, which is a limit of ours",
                self.states,
                self.ports(),
                self.variables,
                self.rows(),
                self.columns(),
                self.rows(),
                self.variables
            ));
        }
        if self.controls.len() > KNOBS {
            return Err(format!(
                "the circuit has {} controls, and a live model is turned by {KNOBS} at most, \
                 which is a limit of ours",
                self.controls.len()
            ));
        }
        // And whatever else whoever plays would not take of its bytes
        // (a control's name longer than a model's count goes to, a
        // figure that is no number) is said now, as it would be then:
        // a model that compiles is one an engine takes.
        if let Err(why) = Self::from_bytes(&self.to_bytes()) {
            return Err(format!(
                "the circuit makes a live model that nothing would play: {why}"
            ));
        }
        Ok(())
    }

    /// How many voltages its devices are asked at, which is how many
    /// currents they give.
    pub fn ports(&self) -> usize {
        self.devices.iter().map(Device::size).sum()
    }

    /// The rows of its matrices.
    pub fn rows(&self) -> usize {
        self.states + 1 + self.ports()
    }

    /// The columns of its matrices.
    pub fn columns(&self) -> usize {
        self.states + 2 + self.ports()
    }

    /// Samples a second it steps at.
    pub fn stepped(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let over = self.over as f64;
        self.rate * over
    }

    /// The model as bytes, the same for the same model on any computer.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        let count = |out: &mut Vec<u8>, n: usize| {
            out.extend_from_slice(&u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes());
        };
        let number = |out: &mut Vec<u8>, x: f64| out.extend_from_slice(&x.to_le_bytes());
        number(&mut out, self.rate);
        count(&mut out, self.over);
        count(&mut out, self.states);
        count(&mut out, self.variables);
        count(&mut out, self.devices.len());
        for device in &self.devices {
            let (kind, numbers) = device.numbers();
            out.push(kind);
            for x in numbers {
                number(&mut out, x);
            }
        }
        count(&mut out, self.blocks.len());
        for block in &self.blocks {
            count(&mut out, block.len());
            for device in block {
                count(&mut out, *device);
            }
        }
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
                    return Err(
                        "a count in it is over the 4096 a model's goes to, which is a limit of \
                         ours",
                    );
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
        let over = reader.count()?;
        if !OVER.contains(&over) {
            return Err("the model steps a number of times no model does");
        }
        let states = reader.count()?;
        let variables = reader.count()?;
        let mut devices = Vec::new();
        for _ in 0..reader.count()? {
            let kind = reader.take(1)?[0];
            let count = Device::count(kind).ok_or("a device of a kind the model does not know")?;
            let numbers = reader.numbers(count)?;
            devices.push(
                Device::of_numbers(kind, &numbers).ok_or("a device with figures no device has")?,
            );
        }
        let mut blocks = Vec::new();
        let mut seen = vec![false; devices.len()];
        for _ in 0..reader.count()? {
            let mut block = Vec::new();
            for _ in 0..reader.count()? {
                let device = reader.count()?;
                match seen.get_mut(device) {
                    Some(seen) if !*seen => *seen = true,
                    _ => return Err("a device that is not there, or is solved twice"),
                }
                block.push(device);
            }
            if block.is_empty() {
                return Err("a group of no devices");
            }
            blocks.push(block);
        }
        if seen.iter().any(|seen| !seen) {
            return Err("a device that is never solved");
        }
        let ports: usize = devices.iter().map(Device::size).sum();
        let (rows, columns) = (states + 1 + ports, states + 2 + ports);
        if rows * columns > LARGEST {
            return Err("the model says it is larger than a model is");
        }
        let whole = reader.numbers(rows * columns)?;
        let left = reader.numbers(rows * variables)?;
        let right = reader.numbers(variables * columns)?;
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
            if controls.len() > KNOBS {
                return Err("the model has more controls than a model is turned by");
            }
        }
        if !reader.0.is_empty() {
            return Err("there are bytes after the model");
        }
        if nominal.iter().any(|g| *g <= 0.0) {
            return Err("a variable resistance with no nominal value");
        }
        Ok(Self {
            rate,
            over,
            states,
            variables,
            devices,
            blocks,
            whole,
            left,
            right,
            between,
            nominal,
            controls,
        })
    }
}
