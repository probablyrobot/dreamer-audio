//! What plays a compiled model. Everything it needs is made when the
//! model is loaded; after that a block is arithmetic on buffers that
//! are there: no allocation, no lock, nothing that waits.

use crate::linear::{inverse, solve_in_place};
use crate::model::Compiled;

/// A control is followed with this time constant, in seconds, so that a
/// knob turned by steps is heard as turned.
pub const SMOOTHING: f64 = 0.02;
/// The matrices are worked out again at most once in this many samples.
pub const BLOCK: usize = 64;
/// A state smaller than this is nothing: numbers that small are slow on
/// some processors, and are no sound.
const NOTHING: f64 = 1e-30;

/// A model being played.
#[derive(Debug, Clone)]
pub struct Runtime {
    model: Compiled,
    /// `states + 1` rows of `states + 2`: as the controls stand.
    step: Vec<f64>,
    state: Vec<f64>,
    next: Vec<f64>,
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
}

impl Runtime {
    /// Makes everything a model needs, and puts it at rest: every
    /// capacitor charged and every inductor carrying what the supplies
    /// alone give it, where that is settled.
    pub fn new(model: Compiled) -> Self {
        let width = model.states + 2;
        let variables = model.variables;
        let now: Vec<f64> = model.controls.iter().map(|control| control.at).collect();
        let mut runtime = Self {
            step: model.whole.clone(),
            state: vec![0.0; model.states],
            next: vec![0.0; model.states],
            target: now.clone(),
            now,
            current: false,
            ohms: vec![1.0; variables],
            change: vec![0.0; variables],
            square: vec![0.0; variables * variables],
            side: vec![0.0; variables * width],
            refused: 0,
            model,
        };
        runtime.rebuild();
        runtime.rest();
        runtime
    }

    pub fn model(&self) -> &Compiled {
        &self.model
    }

    /// How many controls there are.
    pub fn controls(&self) -> usize {
        self.model.controls.len()
    }

    /// Where a control is going. One that is not there is not set.
    pub fn set(&mut self, control: usize, position: f64) {
        if let Some(target) = self.target.get_mut(control) {
            if position.is_finite() {
                *target = position;
            }
        }
    }

    /// Where a control is now, on its way to where it was set.
    pub fn position(&self, control: usize) -> Option<f64> {
        self.now.get(control).copied()
    }

    /// Puts every control where it is going at once, with nothing
    /// followed.
    pub fn settle(&mut self) {
        self.now.copy_from_slice(&self.target);
        self.current = false;
        self.rebuild();
    }

    pub fn refused(&self) -> u32 {
        self.refused
    }

    /// The state the circuit comes to with no input, where it comes to
    /// one: the supplies have charged what they charge. False, and the
    /// state nothing, where it has no settled state (a capacitor that
    /// nothing discharges).
    pub fn rest(&mut self) -> bool {
        let n = self.model.states;
        let width = n + 2;
        // The state that is its own next: (1 - A) s = b, b being what
        // the one gives.
        let mut system = vec![0.0; n * n];
        let mut constant = vec![0.0; n];
        for row in 0..n {
            for column in 0..n {
                system[row * n + column] =
                    f64::from(u8::from(row == column)) - self.step[row * width + column];
            }
            constant[row] = self.step[row * width + n + 1];
        }
        self.state.fill(0.0);
        let Ok(solved) = inverse(&system, n) else {
            return false;
        };
        for row in 0..n {
            let mut sum = 0.0;
            for column in 0..n {
                sum += solved[row * n + column] * constant[column];
            }
            if !sum.is_finite() {
                self.state.fill(0.0);
                return false;
            }
            self.state[row] = sum;
        }
        true
    }

    /// Works `step` out for where the controls are now.
    fn rebuild(&mut self) {
        if self.current {
            return;
        }
        self.current = true;
        let v = self.model.variables;
        let width = self.model.states + 2;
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
        for row in 0..=self.model.states {
            for column in 0..width {
                let mut sum = self.model.whole[row * width + column];
                for k in 0..v {
                    sum -= self.model.left[row * v + k] * self.side[k * width + column];
                }
                self.step[row * width + column] = sum;
            }
        }
    }

    /// Moves each control towards where it is going, by what `samples`
    /// samples allow.
    fn follow(&mut self, samples: usize) {
        #[allow(clippy::cast_precision_loss)]
        let share = 1.0 - (-(samples as f64) / (SMOOTHING * self.model.rate)).exp();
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

    /// Plays: one sample out for each sample in. The shorter of the two
    /// says how many.
    pub fn process(&mut self, input: &[f64], output: &mut [f64]) {
        let n = self.model.states;
        let width = n + 2;
        let count = input.len().min(output.len());
        let mut done = 0;
        while done < count {
            let block = (count - done).min(BLOCK);
            self.follow(block);
            for at in done..done + block {
                let x = input[at];
                for row in 0..n {
                    let line = &self.step[row * width..(row + 1) * width];
                    let mut sum = line[n] * x + line[n + 1];
                    for column in 0..n {
                        sum += line[column] * self.state[column];
                    }
                    self.next[row] = sum;
                }
                let line = &self.step[n * width..(n + 1) * width];
                let mut y = line[n] * x + line[n + 1];
                for column in 0..n {
                    y += line[column] * self.state[column];
                }
                output[at] = y;
                core::mem::swap(&mut self.state, &mut self.next);
            }
            for state in &mut self.state {
                if state.abs() < NOTHING {
                    *state = 0.0;
                }
            }
            done += block;
        }
    }

    /// What the model does to a sine of a frequency, as the controls
    /// stand: how many times larger it comes out, and how much later in
    /// its cycle, in radians. It is the model's own arithmetic, with
    /// nothing played.
    pub fn response(&self, frequency: f64) -> (f64, f64) {
        let n = self.model.states;
        let width = n + 2;
        let angle = core::f64::consts::TAU * frequency / self.model.rate;
        let (zr, zi) = (angle.cos(), angle.sin());
        // (z - A) s = b in real numbers: twice the size.
        let size = 2 * n;
        let mut system = vec![0.0; size * size];
        let mut right = vec![0.0; size];
        for row in 0..n {
            for column in 0..n {
                let a = self.step[row * width + column];
                let one = f64::from(u8::from(row == column));
                system[row * size + column] = zr * one - a;
                system[row * size + n + column] = -zi * one;
                system[(n + row) * size + column] = zi * one;
                system[(n + row) * size + n + column] = zr * one - a;
            }
            right[row] = self.step[row * width + n];
        }
        if !solve_in_place(&mut system, &mut right, size, 1) {
            return (f64::NAN, f64::NAN);
        }
        // The output of this sample is from the state before it: s is
        // the state after, so the state before is s / z.
        let line = &self.step[n * width..(n + 1) * width];
        let (mut re, mut im) = (0.0, 0.0);
        for column in 0..n {
            re += line[column] * right[column];
            im += line[column] * right[n + column];
        }
        let (re, im) = (re * zr + im * zi + line[n], im * zr - re * zi);
        (re.hypot(im), im.atan2(re))
    }
}
