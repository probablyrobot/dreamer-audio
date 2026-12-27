//! A current that an expression of voltages sets: what a `B` source of
//! a netlist says, read as ngspice reads it and worked out with each
//! voltage's share in it, so that the solver has its slopes.
//!
//! This is how a tube plays, and an op-amp whose input stage runs out
//! of current: their models are subcircuits with such sources in them,
//! and the engine plays the expression that is written, not one of its
//! own.
//!
//! What an expression gives at the edges is ngspice 47's, asked of it:
//! a power is of the base as it is where the exponent is whole and
//! nothing where the base is negative and the exponent is not; `pwr`
//! keeps the base's sign; `u` of nothing is a half; powers are taken
//! from the left, and a minus sign in front binds less than a power.
//! An exponential is held at ten to the ninety-ninth, as there. Where
//! ngspice stops with an error (a logarithm or a root of what is
//! negative) the engine goes on with something finite, so that its
//! solver can come back from a step too far: no circuit that ngspice
//! runs comes to rest there.

use std::collections::BTreeMap;

/// How many steps an expression may be, written out.
pub const LONGEST: usize = 64;
/// How many different numbers it may have.
pub const NUMBERS: usize = 16;
/// How many voltages it may read.
pub const READS: usize = 3;
/// How deep it may be.
const DEEPEST: usize = 16;

/// Where ngspice holds an exponential: at ten to the ninety-ninth.
const MOST: f64 = 1e99;
/// Under this a logarithm goes on as a straight line.
const LEAST: f64 = 1e-12;

/// A function of one thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum One {
    Minus,
    Abs,
    Sqrt,
    Exp,
    Ln,
    Log10,
    Tanh,
    Atan,
    Sin,
    Cos,
    Sinh,
    Cosh,
    Sign,
    /// `u`: nothing below nothing, one above, a half at it.
    Step,
    /// `uramp`: nothing below nothing, the thing itself above.
    Ramp,
}

/// An operation on two things.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Two {
    Plus,
    Less,
    Times,
    Over,
    /// `**`, `^` and `pow`.
    Power,
    /// `pwr`: the power of the size, with the sign.
    SignedPower,
    Min,
    Max,
}

const ONES: [(&str, One); 15] = [
    ("abs", One::Abs),
    ("sqrt", One::Sqrt),
    ("exp", One::Exp),
    ("ln", One::Ln),
    ("log", One::Ln),
    ("log10", One::Log10),
    ("tanh", One::Tanh),
    ("atan", One::Atan),
    ("sin", One::Sin),
    ("cos", One::Cos),
    ("sinh", One::Sinh),
    ("cosh", One::Cosh),
    ("sgn", One::Sign),
    ("u", One::Step),
    ("uramp", One::Ramp),
];

const TWOS: [(&str, Two); 4] = [
    ("pow", Two::Power),
    ("pwr", Two::SignedPower),
    ("min", Two::Min),
    ("max", Two::Max),
];

/// The functions an expression may use, as a netlist writes them.
pub fn functions() -> Vec<&'static str> {
    ONES.iter()
        .map(|(name, _)| *name)
        .chain(TWOS.iter().map(|(name, _)| *name))
        .collect()
}

/// An expression as it is written.
#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    Number(f64),
    /// The voltage from one node to another, the second `0` for ground.
    Volts(String, String),
    One(One, Box<Term>),
    Two(Two, Box<Term>, Box<Term>),
}

fn one(function: One, x: f64) -> f64 {
    of_one(function, x).0
}

fn two(operation: Two, a: f64, b: f64) -> f64 {
    of_two(operation, a, b, false).0
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    names: &'a dyn Fn(&str) -> String,
    values: &'a BTreeMap<String, f64>,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn sum(&mut self) -> Result<Term, String> {
        let mut left = self.product()?;
        while let Some(sign @ (b'+' | b'-')) = self.peek() {
            self.at += 1;
            let right = self.product()?;
            let operation = if sign == b'+' { Two::Plus } else { Two::Less };
            left = Term::Two(operation, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn product(&mut self) -> Result<Term, String> {
        let mut left = self.signed()?;
        loop {
            let operation = match (self.peek(), self.text.get(self.at + 1)) {
                (Some(b'*'), next) if next != Some(&b'*') => Two::Times,
                (Some(b'/'), _) => Two::Over,
                _ => return Ok(left),
            };
            self.at += 1;
            let right = self.signed()?;
            left = Term::Two(operation, Box::new(left), Box::new(right));
        }
    }

    fn signed(&mut self) -> Result<Term, String> {
        match self.peek() {
            Some(b'-') => {
                self.at += 1;
                Ok(Term::One(One::Minus, Box::new(self.signed()?)))
            }
            Some(b'+') => {
                self.at += 1;
                self.signed()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<Term, String> {
        let mut left = self.primary()?;
        loop {
            match (self.peek(), self.text.get(self.at + 1)) {
                (Some(b'*'), Some(b'*')) => self.at += 2,
                (Some(b'^'), _) => self.at += 1,
                _ => return Ok(left),
            }
            // An exponent may carry its own sign: `x**-2`.
            let right = match self.peek() {
                Some(b'-') => {
                    self.at += 1;
                    Term::One(One::Minus, Box::new(self.primary()?))
                }
                Some(b'+') => {
                    self.at += 1;
                    self.primary()?
                }
                _ => self.primary()?,
            };
            left = Term::Two(Two::Power, Box::new(left), Box::new(right));
        }
    }

    fn closed(&mut self, by: u8) -> Result<(), String> {
        if self.peek() == Some(by) {
            self.at += 1;
            Ok(())
        } else {
            Err(format!("a `{}` is missing", by as char))
        }
    }

    fn primary(&mut self) -> Result<Term, String> {
        match self.peek() {
            Some(open @ (b'(' | b'{')) => {
                self.at += 1;
                let inner = self.sum()?;
                self.closed(if open == b'(' { b')' } else { b'}' })?;
                Ok(inner)
            }
            Some(c) if c.is_ascii_digit() || c == b'.' => {
                let from = self.at;
                while matches!(self.peek(), Some(c) if c.is_ascii_digit() || c == b'.') {
                    self.at += 1;
                }
                // `1e-3`, and not the `e` of a name that follows.
                if self.peek() == Some(b'e') {
                    let sign = usize::from(matches!(self.text.get(self.at + 1), Some(b'+' | b'-')));
                    if matches!(self.text.get(self.at + 1 + sign), Some(c) if c.is_ascii_digit()) {
                        self.at += 1 + sign;
                        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                            self.at += 1;
                        }
                    }
                }
                while matches!(self.peek(), Some(c) if c.is_ascii_alphabetic()) {
                    self.at += 1;
                }
                let written = core::str::from_utf8(&self.text[from..self.at]).unwrap_or_default();
                crate::deck::number(written)
                    .map(Term::Number)
                    .ok_or_else(|| format!("`{written}` is not a number"))
            }
            Some(c) if c.is_ascii_alphabetic() || c == b'_' => {
                let from = self.at;
                while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == b'_') {
                    self.at += 1;
                }
                let name = core::str::from_utf8(&self.text[from..self.at]).unwrap_or_default();
                if self.peek() != Some(b'(') {
                    return self
                        .values
                        .get(name)
                        .copied()
                        .map(Term::Number)
                        .ok_or_else(|| {
                            format!("`{name}` is neither a number nor a parameter of its model")
                        });
                }
                self.at += 1;
                if name == "v" {
                    let node = |reader: &mut Self| -> String {
                        let from = reader.at;
                        while matches!(reader.peek(), Some(c) if c != b',' && c != b')') {
                            reader.at += 1;
                        }
                        let written =
                            core::str::from_utf8(&reader.text[from..reader.at]).unwrap_or_default();
                        (reader.names)(written)
                    };
                    let first = node(self);
                    let second = if self.peek() == Some(b',') {
                        self.at += 1;
                        node(self)
                    } else {
                        "0".to_owned()
                    };
                    self.closed(b')')?;
                    return Ok(Term::Volts(first, second));
                }
                if let Some((_, function)) = ONES.iter().find(|(known, _)| *known == name) {
                    let inner = self.sum()?;
                    self.closed(b')')?;
                    return Ok(Term::One(*function, Box::new(inner)));
                }
                if let Some((_, operation)) = TWOS.iter().find(|(known, _)| *known == name) {
                    let first = self.sum()?;
                    self.closed(b',')?;
                    let second = self.sum()?;
                    self.closed(b')')?;
                    return Ok(Term::Two(*operation, Box::new(first), Box::new(second)));
                }
                Err(match name {
                    "i" => "it reads a current, and the live engine reads only voltages".to_owned(),
                    _ => format!(
                        "it uses `{name}`, which is not a function the live engine has ({})",
                        functions().join(", ")
                    ),
                })
            }
            Some(c) => Err(format!(
                "it has a `{}` where the live engine reads none",
                c as char
            )),
            None => Err("it ends too soon".to_owned()),
        }
    }
}

impl Term {
    /// Reads an expression written in lower case with no spaces in it.
    /// `names` gives a node its name in the whole netlist, and `values`
    /// are its model's parameters.
    pub fn read(
        text: &str,
        names: &dyn Fn(&str) -> String,
        values: &BTreeMap<String, f64>,
    ) -> Result<Self, String> {
        let mut reader = Reader {
            text: text.as_bytes(),
            at: 0,
            names,
            values,
        };
        let term = reader.sum()?;
        match reader.peek() {
            None => Ok(term.folded()),
            Some(c) => Err(format!(
                "it has a `{}` where the live engine reads none",
                c as char
            )),
        }
    }

    /// The same with every part that is only numbers worked out.
    fn folded(self) -> Self {
        match self {
            Self::One(function, inner) => match inner.folded() {
                Self::Number(x) => Self::Number(one(function, x)),
                inner => Self::One(function, Box::new(inner)),
            },
            Self::Two(operation, a, b) => match (a.folded(), b.folded()) {
                (Self::Number(a), Self::Number(b)) => Self::Number(two(operation, a, b)),
                // Over a number is times one over it, which is worked
                // out once and not at every asking.
                (a, Self::Number(b)) if operation == Two::Over && b != 0.0 => {
                    Self::Two(Two::Times, Box::new(a), Box::new(Self::Number(1.0 / b)))
                }
                (a, b) => Self::Two(operation, Box::new(a), Box::new(b)),
            },
            other => other,
        }
    }

    /// Whether it reads a node's voltage.
    pub fn reads(&self, node: &str) -> bool {
        match self {
            Self::Number(_) => false,
            Self::Volts(a, b) => a == node || b == node,
            Self::One(_, inner) => inner.reads(node),
            Self::Two(_, a, b) => a.reads(node) || b.reads(node),
        }
    }

    /// The same with a node's voltage to ground written out as what
    /// sets it.
    pub fn with(self, node: &str, set: &Self) -> Self {
        match self {
            Self::Volts(a, b) if a == node || b == node => {
                let side = |name: String| {
                    if name == node {
                        set.clone()
                    } else if name == "0" {
                        Self::Number(0.0)
                    } else {
                        Self::Volts(name, "0".to_owned())
                    }
                };
                Self::Two(Two::Less, Box::new(side(a)), Box::new(side(b))).tidied()
            }
            Self::One(function, inner) => Self::One(function, Box::new(inner.with(node, set))),
            Self::Two(operation, a, b) => Self::Two(
                operation,
                Box::new(a.with(node, set)),
                Box::new(b.with(node, set)),
            ),
            other => other,
        }
    }

    /// Something less nothing is the thing.
    fn tidied(self) -> Self {
        match self {
            Self::Two(Two::Less, a, b) if *b == Self::Number(0.0) => *a,
            other => other,
        }
    }

    /// It as a sum of nodes' voltages each times a number, and a fixed
    /// part, where it is one.
    pub fn sum(&self) -> Option<(BTreeMap<String, f64>, f64)> {
        let scaled = |(mut terms, fixed): (BTreeMap<String, f64>, f64), by: f64| {
            terms.values_mut().for_each(|x| *x *= by);
            (terms, fixed * by)
        };
        match self {
            Self::Number(x) => Some((BTreeMap::new(), *x)),
            Self::Volts(a, b) => {
                let mut terms = BTreeMap::new();
                for (node, by) in [(a, 1.0), (b, -1.0)] {
                    if node != "0" {
                        *terms.entry(node.clone()).or_insert(0.0) += by;
                    }
                }
                Some((terms, 0.0))
            }
            Self::One(One::Minus, inner) => Some(scaled(inner.sum()?, -1.0)),
            Self::Two(operation @ (Two::Plus | Two::Less), a, b) => {
                let ((mut terms, fixed), (more, other)) = (a.sum()?, b.sum()?);
                let sign = if *operation == Two::Plus { 1.0 } else { -1.0 };
                for (node, by) in more {
                    *terms.entry(node).or_insert(0.0) += sign * by;
                }
                Some((terms, fixed + sign * other))
            }
            Self::Two(Two::Times, a, b) => match (a.sum()?, b.sum()?) {
                ((terms, by), other) | (other, (terms, by)) if terms.is_empty() => {
                    Some(scaled(other, by))
                }
                _ => None,
            },
            Self::Two(Two::Over, a, b) => match b.sum()? {
                (terms, by) if terms.is_empty() && by != 0.0 => Some(scaled(a.sum()?, 1.0 / by)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The voltages it reads, each from one node to another, in the
    /// order it reads them first.
    fn read_of(&self, into: &mut Vec<(String, String)>) {
        match self {
            Self::Number(_) => {}
            Self::Volts(a, b) => {
                let pair = (a.clone(), b.clone());
                if !into.contains(&pair) {
                    into.push(pair);
                }
            }
            Self::One(_, inner) => inner.read_of(into),
            Self::Two(_, a, b) => {
                a.read_of(into);
                b.read_of(into);
            }
        }
    }

    /// It as steps to work out, and the voltages those read. What is
    /// too long, too deep or reads too much is said.
    pub fn written(&self) -> Result<(Written, Vec<(String, String)>), String> {
        let mut reads = Vec::new();
        self.read_of(&mut reads);
        if reads.len() > READS {
            return Err(format!(
                "it reads {} voltages, and the live engine plays an expression of at most {READS}",
                reads.len()
            ));
        }
        let mut turns = Vec::new();
        self.turns(&reads, &mut turns);
        let turn = match turns.as_slice() {
            [first, rest @ ..] if rest.iter().all(|other| other == first) => Some(*first),
            _ => None,
        };
        let mut written = Written {
            len: 0,
            reads: u8::try_from(reads.len()).unwrap_or(0),
            steps: [0; LONGEST],
            numbers: [0.0; NUMBERS],
            turns: turn.map_or(0, |(which, _)| which + 1),
            turn: turn.map_or(0.0, |(_, at)| at),
        };
        let mut numbers = 0;
        self.write(&mut written, &mut numbers, &reads)?;
        if written.deepest().is_none_or(|deepest| deepest > DEEPEST) {
            return Err("it is nested deeper than the live engine plays".to_owned());
        }
        Ok((written, reads))
    }

    /// The voltages either side of which a `tanh` or an `atan` of it
    /// levels off, each with which of the voltages read it is: where
    /// what the function is of comes to nothing, that being one of the
    /// voltages read times a number, and a fixed part.
    fn turns(&self, reads: &[(String, String)], into: &mut Vec<(u8, f64)>) {
        match self {
            Self::Number(_) | Self::Volts(..) => {}
            Self::One(function, inner) => {
                if matches!(function, One::Tanh | One::Atan)
                    && let Some((terms, fixed)) = inner.sum()
                {
                    for (which, (a, b)) in (0_u8..).zip(reads) {
                        let Some(by) = terms.get(a).copied().filter(|by| *by != 0.0) else {
                            continue;
                        };
                        // The voltage from a to b and nothing else: as
                        // much of b the other way, or b being ground.
                        let whole = if b == "0" {
                            terms.len() == 1
                        } else {
                            terms.len() == 2 && terms.get(b) == Some(&-by)
                        };
                        if whole {
                            into.push((which, -fixed / by));
                        }
                    }
                }
                inner.turns(reads, into);
            }
            Self::Two(_, a, b) => {
                a.turns(reads, into);
                b.turns(reads, into);
            }
        }
    }

    fn write(
        &self,
        written: &mut Written,
        numbers: &mut usize,
        reads: &[(String, String)],
    ) -> Result<(), String> {
        let push = |written: &mut Written, step: u8| -> Result<(), String> {
            if usize::from(written.len) == LONGEST {
                return Err(format!(
                    "it is longer than the {LONGEST} steps the live engine plays"
                ));
            }
            written.steps[usize::from(written.len)] = step;
            written.len += 1;
            Ok(())
        };
        match self {
            Self::Number(x) => {
                let at = number_at(written, numbers, *x)?;
                push(written, NUMBER + at)
            }
            Self::Volts(a, b) => {
                let at = reads
                    .iter()
                    .position(|(x, y)| x == a && y == b)
                    .unwrap_or(0);
                push(written, VOLTS + u8::try_from(at).unwrap_or(0))
            }
            Self::One(function, inner) => {
                inner.write(written, numbers, reads)?;
                push(written, ONE + *function as u8)
            }
            // A number on one side goes with the operation, and not
            // on the pile.
            Self::Two(operation, a, b) => match (a.as_ref(), b.as_ref()) {
                (other, Self::Number(x)) | (Self::Number(x), other) => {
                    let side = if matches!(b.as_ref(), Self::Number(_)) {
                        RIGHT
                    } else {
                        LEFT
                    };
                    other.write(written, numbers, reads)?;
                    let at = number_at(written, numbers, *x)?;
                    push(written, side + *operation as u8)?;
                    push(written, at)
                }
                _ => {
                    a.write(written, numbers, reads)?;
                    b.write(written, numbers, reads)?;
                    push(written, TWO + *operation as u8)
                }
            },
        }
    }
}

/// Where a number is among an expression's, put there if it is new.
fn number_at(written: &mut Written, numbers: &mut usize, x: f64) -> Result<u8, String> {
    let at = match written.numbers[..*numbers]
        .iter()
        .position(|has| has.to_bits() == x.to_bits())
    {
        Some(at) => at,
        None if *numbers == NUMBERS => {
            return Err(format!(
                "it has more than the {NUMBERS} different numbers the live engine plays"
            ));
        }
        None => {
            written.numbers[*numbers] = x;
            *numbers += 1;
            *numbers - 1
        }
    };
    Ok(u8::try_from(at).unwrap_or(0))
}

// What a step is: a number of the expression's, one of the voltages, a
// function of the last thing, an operation on the last two, or one on
// the last and a number, which the next step then says: on the right
// of it, or on the left.
const NUMBER: u8 = 0;
const VOLTS: u8 = 32;
const ONE: u8 = 64;
const TWO: u8 = 96;
const RIGHT: u8 = 128;
const LEFT: u8 = 160;

const ONE_OF: [One; 15] = [
    One::Minus,
    One::Abs,
    One::Sqrt,
    One::Exp,
    One::Ln,
    One::Log10,
    One::Tanh,
    One::Atan,
    One::Sin,
    One::Cos,
    One::Sinh,
    One::Cosh,
    One::Sign,
    One::Step,
    One::Ramp,
];

const TWO_OF: [Two; 8] = [
    Two::Plus,
    Two::Less,
    Two::Times,
    Two::Over,
    Two::Power,
    Two::SignedPower,
    Two::Min,
    Two::Max,
];

/// A thing and how it changes with each voltage read.
type Dual = [f64; 1 + READS];

/// A function of a thing: what it comes to, and its change with it.
#[inline]
fn of_one(function: One, x: f64) -> (f64, f64) {
    match function {
        One::Minus => (-x, -1.0),
        One::Abs => (
            x.abs(),
            if x > 0.0 {
                1.0
            } else if x < 0.0 {
                -1.0
            } else {
                0.0
            },
        ),
        One::Sqrt => {
            if x > 0.0 {
                let root = x.sqrt();
                (root, 0.5 * root / x)
            } else {
                (0.0, 0.0)
            }
        }
        One::Exp => {
            let grown = x.exp();
            if grown < MOST {
                (grown, grown)
            } else {
                // Held where ngspice holds it, with the slope it came
                // there by, so that the solver knows its way back.
                (MOST, MOST)
            }
        }
        One::Ln | One::Log10 => {
            let (value, slope) = if x >= LEAST {
                (x.ln(), 1.0 / x)
            } else {
                (LEAST.ln() + (x - LEAST) / LEAST, 1.0 / LEAST)
            };
            if function == One::Ln {
                (value, slope)
            } else {
                (
                    value / core::f64::consts::LN_10,
                    slope / core::f64::consts::LN_10,
                )
            }
        }
        One::Tanh => {
            let t = x.tanh();
            (t, 1.0 - t * t)
        }
        One::Atan => (x.atan(), 1.0 / (1.0 + x * x)),
        One::Sin => (x.sin(), x.cos()),
        One::Cos => (x.cos(), -x.sin()),
        One::Sinh => (x.sinh(), x.cosh()),
        One::Cosh => (x.cosh(), x.sinh()),
        One::Sign => (
            if x > 0.0 {
                1.0
            } else if x < 0.0 {
                -1.0
            } else {
                0.0
            },
            0.0,
        ),
        One::Step => (
            if x > 0.0 {
                1.0
            } else if x < 0.0 {
                0.0
            } else {
                0.5
            },
            0.0,
        ),
        One::Ramp => {
            if x > 0.0 {
                (x, 1.0)
            } else {
                (0.0, 0.0)
            }
        }
    }
}

/// A power as ngspice takes one: its value, its change with the base
/// and, where that is `wanted`, with the exponent.
#[inline]
fn power(base: f64, exponent: f64, wanted: bool) -> (f64, f64, f64) {
    if base > 0.0 {
        let value = base.powf(exponent);
        (
            value,
            exponent * value / base,
            if wanted { value * base.ln() } else { 0.0 },
        )
    } else if base == 0.0 {
        if exponent == 0.0 {
            (1.0, 0.0, 0.0)
        } else if exponent == 1.0 {
            (0.0, 1.0, 0.0)
        } else {
            (0.0, 0.0, 0.0)
        }
    } else if exponent == exponent.round() {
        let value = base.powf(exponent);
        (value, exponent * value / base, 0.0)
    } else {
        (0.0, 0.0, 0.0)
    }
}

/// An operation on two things: what it comes to, and its change with
/// the one and with the other. `second` says whether the change with
/// the other is wanted, where that is dear.
#[inline]
fn of_two(operation: Two, a: f64, b: f64, second: bool) -> (f64, f64, f64) {
    match operation {
        Two::Plus => (a + b, 1.0, 1.0),
        Two::Less => (a - b, 1.0, -1.0),
        Two::Times => (a * b, b, a),
        Two::Over => {
            let under = 1.0 / b;
            let value = a * under;
            (value, under, -value * under)
        }
        Two::Power => power(a, b, second),
        Two::SignedPower => {
            let (value, by_a, by_b) = power(a.abs(), b, second);
            if a < 0.0 {
                (-value, by_a, -by_b)
            } else {
                (value, by_a, by_b)
            }
        }
        Two::Min => {
            if a <= b {
                (a, 1.0, 0.0)
            } else {
                (b, 0.0, 1.0)
            }
        }
        Two::Max => {
            if a >= b {
                (a, 1.0, 0.0)
            } else {
                (b, 0.0, 1.0)
            }
        }
    }
}

/// An expression as steps to work out: each puts a number or a voltage
/// on a pile, or works on what is on top of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Written {
    len: u8,
    reads: u8,
    steps: [u8; LONGEST],
    numbers: [f64; NUMBERS],
    /// Whether it levels off either side of some voltage of one of
    /// those it reads: nothing, or one more than which of them, and the
    /// voltage.
    turns: u8,
    turn: f64,
}

impl Written {
    /// Which of the voltages it reads it levels off either side of,
    /// and where, when it has a `tanh` or an `atan` of one of them and
    /// of no other.
    pub fn turn(&self) -> Option<(usize, f64)> {
        (self.turns > 0).then(|| (usize::from(self.turns - 1), self.turn))
    }

    /// How many voltages it reads.
    pub fn reads(&self) -> usize {
        usize::from(self.reads)
    }

    /// How deep its pile gets, or nothing for steps that are not an
    /// expression: one that takes from an empty pile, leaves more than
    /// one thing on it, or asks for a number or a voltage it has not.
    fn deepest(&self) -> Option<usize> {
        let (mut depth, mut deepest) = (0_usize, 0);
        // Whether this step is the number the one before works with.
        let mut skip = false;
        for step in &self.steps[..usize::from(self.len)] {
            if skip {
                if usize::from(*step) >= NUMBERS {
                    return None;
                }
                skip = false;
                continue;
            }
            match *step {
                step if step < VOLTS => {
                    if usize::from(step - NUMBER) >= NUMBERS {
                        return None;
                    }
                    depth += 1;
                }
                step if step < ONE => {
                    if step - VOLTS >= self.reads {
                        return None;
                    }
                    depth += 1;
                }
                step if step < TWO => {
                    if usize::from(step - ONE) >= ONE_OF.len() || depth < 1 {
                        return None;
                    }
                }
                step if step < RIGHT => {
                    if usize::from(step - TWO) >= TWO_OF.len() || depth < 2 {
                        return None;
                    }
                    depth -= 1;
                }
                step => {
                    // The number it works with is the next step.
                    let which = if step < LEFT {
                        step - RIGHT
                    } else {
                        step - LEFT
                    };
                    if usize::from(which) >= TWO_OF.len() || depth < 1 {
                        return None;
                    }
                    skip = true;
                }
            }
            deepest = deepest.max(depth);
        }
        (depth == 1 && !skip).then_some(deepest)
    }

    /// What it comes to at some voltages, and its change with each of
    /// them, written into `slopes`.
    pub fn at(&self, volts: &[f64], slopes: &mut [f64]) -> f64 {
        let reads = usize::from(self.reads);
        let mut pile = [[0.0; 1 + READS]; DEEPEST];
        let mut top = 0;
        let steps = &self.steps[..usize::from(self.len)];
        let mut at = 0;
        while at < steps.len() {
            let step = steps[at];
            at += 1;
            if step < VOLTS {
                pile[top] = [self.numbers[usize::from(step - NUMBER)], 0.0, 0.0, 0.0];
                top += 1;
            } else if step < ONE {
                let which = usize::from(step - VOLTS);
                pile[top] = [volts[which], 0.0, 0.0, 0.0];
                pile[top][1 + which] = 1.0;
                top += 1;
            } else if step < TWO {
                let x = &mut pile[top - 1];
                let (value, slope) = of_one(ONE_OF[usize::from(step - ONE)], x[0]);
                *x = [value, slope * x[1], slope * x[2], slope * x[3]];
            } else if step < RIGHT {
                let (a, b): (Dual, Dual) = (pile[top - 2], pile[top - 1]);
                let second = b[1] != 0.0 || b[2] != 0.0 || b[3] != 0.0;
                let (value, by_a, by_b) =
                    of_two(TWO_OF[usize::from(step - TWO)], a[0], b[0], second);
                pile[top - 2] = [
                    value,
                    by_a * a[1] + by_b * b[1],
                    by_a * a[2] + by_b * b[2],
                    by_a * a[3] + by_b * b[3],
                ];
                top -= 1;
            } else {
                let number = self.numbers[usize::from(steps[at])];
                at += 1;
                let x = &mut pile[top - 1];
                let (value, slope) = if step < LEFT {
                    match TWO_OF[usize::from(step - RIGHT)] {
                        Two::Plus => (x[0] + number, 1.0),
                        Two::Less => (x[0] - number, 1.0),
                        Two::Times => (x[0] * number, number),
                        operation => {
                            let (value, slope, _) = of_two(operation, x[0], number, false);
                            (value, slope)
                        }
                    }
                } else {
                    match TWO_OF[usize::from(step - LEFT)] {
                        Two::Plus => (number + x[0], 1.0),
                        Two::Less => (number - x[0], -1.0),
                        Two::Times => (number * x[0], number),
                        operation => {
                            let (value, _, slope) = of_two(operation, number, x[0], true);
                            (value, slope)
                        }
                    }
                };
                *x = [value, slope * x[1], slope * x[2], slope * x[3]];
            }
        }
        slopes[..reads].copy_from_slice(&pile[0][1..=reads]);
        pile[0][0]
    }

    /// Its numbers, in the order [`Self::of_numbers`] reads them.
    pub fn numbers(&self) -> Vec<f64> {
        let mut out = vec![f64::from(self.len), f64::from(self.reads)];
        out.extend(self.steps.iter().map(|step| f64::from(*step)));
        out.extend(self.numbers);
        out.extend([f64::from(self.turns), self.turn]);
        out
    }

    /// How many numbers one is written as.
    pub const COUNT: usize = 4 + LONGEST + NUMBERS;

    /// One from its numbers, where they are an expression.
    pub fn of_numbers(n: &[f64]) -> Option<Self> {
        if n.len() != Self::COUNT {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let byte = |x: f64| ((0.0..=255.0).contains(&x) && x == x.trunc()).then_some(x as u8);
        let (len, reads) = (byte(n[0])?, byte(n[1])?);
        if len == 0 || usize::from(len) > LONGEST || reads == 0 || usize::from(reads) > READS {
            return None;
        }
        let turns = byte(n[Self::COUNT - 2]).filter(|turns| *turns <= reads)?;
        let mut written = Self {
            len,
            reads,
            steps: [0; LONGEST],
            numbers: [0.0; NUMBERS],
            turns,
            turn: n[Self::COUNT - 1],
        };
        for (step, x) in written.steps.iter_mut().zip(&n[2..]) {
            *step = byte(*x)?;
        }
        written
            .numbers
            .copy_from_slice(&n[2 + LONGEST..2 + LONGEST + NUMBERS]);
        (written.turn.is_finite()
            && written.numbers.iter().all(|x| x.is_finite())
            && written.deepest().is_some_and(|deepest| deepest <= DEEPEST))
        .then_some(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Term, String> {
        let values: BTreeMap<String, f64> =
            [("mu".to_owned(), 100.0), ("ex".to_owned(), 1.4)].into();
        Term::read(text, &|node| node.to_owned(), &values)
    }

    fn at(text: &str, volts: &[f64]) -> (f64, Vec<f64>) {
        let (written, reads) = read(text).unwrap().written().unwrap();
        let mut slopes = vec![0.0; reads.len()];
        let value = written.at(volts, &mut slopes);
        (value, slopes)
    }

    /// What ngspice 47 answers for each, asked with a at -2 volts, b at
    /// 3 and c at a half.
    #[test]
    fn an_expression_comes_to_what_ngspice_makes_of_it() {
        for (text, volts, answer) in [
            ("v(a)**3", vec![-2.0], -8.0),
            ("v(a)^2.5", vec![-2.0], 0.0),
            ("pow(v(a),3)", vec![-2.0], -8.0),
            ("pwr(v(a),3)", vec![-2.0], -8.0),
            ("pwr(v(a),2)", vec![-2.0], -4.0),
            ("log(v(b))", vec![3.0], 1.098_612),
            ("log10(v(b))", vec![3.0], 0.477_121_3),
            ("uramp(v(a))+uramp(v(b))", vec![-2.0, 3.0], 3.0),
            ("u(v(a))+2*u(v(b))", vec![-2.0, 3.0], 2.0),
            ("sgn(v(a))", vec![-2.0], -1.0),
            ("min(v(a),v(b))+10*max(v(a),v(b))", vec![-2.0, 3.0], 28.0),
            ("-v(b)**2", vec![3.0], -9.0),
            ("atan(v(c))+tanh(v(c))", vec![0.5], 0.925_764_8),
            ("v(b,a)", vec![5.0], 5.0),
            ("abs(v(a))", vec![-2.0], 2.0),
            ("u(0*v(a))", vec![-2.0], 0.5),
            ("v(a)**2", vec![-2.0], 4.0),
            ("1e3*v(c)+2k*v(c)+1meg*0+3m", vec![0.5], 1500.003),
            ("ln(1+exp(v(b)*400))", vec![1.0], 227.9559),
            ("2*-v(b)", vec![1.0], -2.0),
            ("{v(b)*2}+1", vec![1.0], 3.0),
            ("v(b)*2+{1+1}", vec![1.0], 4.0),
        ] {
            let (value, _) = at(text, &volts);
            assert!(
                (value - answer).abs() <= 1e-6 * answer.abs().max(1.0),
                "{text}: {value}, and ngspice says {answer}"
            );
        }
        // Numbers alone are worked out as they are read.
        assert_eq!(read("2**3**2").unwrap(), Term::Number(64.0));
        assert_eq!(read("1/mu+ex").unwrap(), Term::Number(1.41));
    }

    /// Each slope is the change of the value, held to a difference
    /// taken either side.
    #[test]
    fn the_slopes_are_the_values_changes() {
        for (text, volts) in [
            (
                "v(p,k)/600*ln(1+exp(600*(1/mu+v(g,k)/sqrt(300+v(p,k)*v(p,k)))))",
                vec![180.0, -1.2],
            ),
            (
                "2*uramp(v(p,k)/600*ln(1+exp(600*(1/mu+v(g,k)/sqrt(300+v(p,k)*v(p,k))))))**ex/1060",
                vec![250.0, -2.0],
            ),
            ("689u*tanh(1.45*v(inp,inn))", vec![0.3]),
            (
                "uramp(v(s,k)/11+v(g,k))**1.35/4200*atan(v(p,k)/24)",
                vec![300.0, -20.0, 150.0],
            ),
            (
                "pwr(v(a),1.5)*cos(v(b))-sinh(v(a))/cosh(v(b))",
                vec![-0.7, 0.4],
            ),
            ("min(v(a),2*v(b))*max(v(a),v(b))+abs(v(a))", vec![1.5, 0.5]),
            ("exp(v(a))/log10(v(b))+sin(v(a))**2", vec![0.3, 7.0]),
        ] {
            let (_, slopes) = at(text, &volts);
            for (which, slope) in slopes.iter().enumerate() {
                let by = 1e-6 * volts[which].abs().max(1.0);
                let (mut up, mut down) = (volts.clone(), volts.clone());
                up[which] += by;
                down[which] -= by;
                let measured = (at(text, &up).0 - at(text, &down).0) / (2.0 * by);
                assert!(
                    (slope - measured).abs() <= 1e-6 * measured.abs().max(1e-9),
                    "{text}, voltage {which}: {slope}, and by difference {measured}"
                );
            }
        }
    }

    #[test]
    fn what_cannot_be_read_is_said() {
        for (text, why) in [
            ("i(v1)*2", "it reads a current"),
            (
                "gamma(v(a))",
                "`gamma`, which is not a function the live engine has",
            ),
            (
                "v(a)*kp",
                "`kp` is neither a number nor a parameter of its model",
            ),
            (
                "v(a)>1?2:3",
                "it has a `>` where the live engine reads none",
            ),
            ("(v(a)+1", "a `)` is missing"),
            ("v(a)+", "it ends too soon"),
            ("min(v(a))", "a `,` is missing"),
        ] {
            let problem = read(text).unwrap_err();
            assert!(problem.contains(why), "{text}: {problem}");
        }
        let many = read("v(a)+v(b)*v(c)+v(d)*v(a)")
            .unwrap()
            .written()
            .unwrap_err();
        assert!(many.contains("it reads 4 voltages"), "{many}");
        let long = (0..40).map(|n| format!("v(a)**{n}.5")).collect::<Vec<_>>();
        let long = read(&long.join("+")).unwrap().written().unwrap_err();
        assert!(long.contains("longer than the 64 steps") || long.contains("different numbers"));
    }

    #[test]
    fn a_node_set_by_an_expression_is_written_out_where_it_is_read() {
        let set = read("2*v(g,k)").unwrap();
        let through = read("uramp(v(e1))**ex+v(e1,k)+v(p,e1)").unwrap();
        assert!(through.reads("e1") && !through.reads("e2"));
        let whole = through.with("e1", &set);
        assert!(!whole.reads("e1"));
        let (written, reads) = whole.written().unwrap();
        assert_eq!(
            reads,
            [("g", "k"), ("k", "0"), ("p", "0")]
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
                .to_vec()
        );
        // g to k at 1.5 V, k at 0.25 V, p at 9 V.
        let value = written.at(&[1.5, 0.25, 9.0], &mut [0.0; 3]);
        let hand = 3.0_f64.powf(1.4) + (3.0 - 0.25) + (9.0 - 3.0);
        assert!((value - hand).abs() < 1e-12, "{value} {hand}");
    }

    #[test]
    fn a_sum_of_voltages_is_known_for_one() {
        let (terms, fixed) = read("(v(vp)+v(vn))/2+3*(v(a,b)-1)").unwrap().sum().unwrap();
        assert_eq!(fixed, -3.0);
        assert_eq!(
            terms.into_iter().collect::<Vec<_>>(),
            [("a", 3.0), ("b", -3.0), ("vn", 0.5), ("vp", 0.5)]
                .map(|(node, by)| (node.to_owned(), by))
                .to_vec()
        );
        assert!(read("v(a)*v(b)").unwrap().sum().is_none());
        assert!(read("tanh(v(a))").unwrap().sum().is_none());
        assert!(read("2/v(a)").unwrap().sum().is_none());
    }

    #[test]
    fn a_law_is_its_numbers_and_numbers_that_are_none_are_refused() {
        let (written, _) = read("689u*tanh(1.45*v(inp,inn))")
            .unwrap()
            .written()
            .unwrap();
        let numbers = written.numbers();
        assert_eq!(numbers.len(), Written::COUNT);
        assert_eq!(Written::of_numbers(&numbers), Some(written));
        // A step that takes from an empty pile, a voltage it has not,
        // a step that is none, a number that is not finite.
        for (at, value) in [(2, 96.0), (2, 34.0), (3, 250.0), (2 + LONGEST, f64::NAN)] {
            let mut wrong = numbers.clone();
            wrong[at] = value;
            assert_eq!(Written::of_numbers(&wrong), None, "{at} {value}");
        }
        assert_eq!(Written::of_numbers(&numbers[1..]), None);
        // It levels off either side of nothing between its inputs; one
        // whose functions are of different places, or of two voltages
        // together, or that has no such function, has no such place.
        assert_eq!(written.turn(), Some((0, 0.0)));
        let turn = |text: &str| read(text).unwrap().written().unwrap().0.turn();
        assert_eq!(turn("atan(2*v(a)-3)+tanh(4*v(a)-6)"), Some((0, 1.5)));
        // Of one voltage among those it reads, as a pentode's plate.
        assert_eq!(turn("v(g,k)*atan(v(p,k)/24)"), Some((1, 0.0)));
        assert_eq!(turn("atan(v(p,k)+v(g,k))"), None);
        assert_eq!(turn("atan(v(a))+tanh(v(a)-1)"), None);
        assert_eq!(turn("tanh(v(a))*v(b)"), Some((0, 0.0)));
        assert_eq!(turn("exp(v(a))"), None);
    }
}
