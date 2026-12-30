//! The live engine (`docs/live.md`): a circuit's netlist compiled to a
//! model that is played a sample at a time, with its knobs turned while
//! it plays.
//!
//! Two halves. The **compiler** ([`deck`], [`compile`]) reads the
//! netlist the offline run is given, the very text, and solves its
//! linear part once: what is left is a matrix from the circuit's state
//! and its input to its next state and its output, and beside it the
//! few small matrices by which a potentiometer or a switch changes that
//! one (a low-rank update, Woodbury's). The **runtime** ([`runtime`])
//! plays a compiled model: fixed buffers made when the model is loaded,
//! and after that no allocation, no lock, nothing that waits.
//!
//! Capacitors and inductors are their trapezoidal companions, so the
//! model is the circuit as trapezoidal integration has it, at a fixed
//! step. ngspice is what a model is held to, and never what plays.
//!
//! What bends a signal is solved for at each step: diodes, bipolar
//! transistors and JFETs by their own equations ([`device`]), and a
//! current that an expression of voltages sets by that expression
//! ([`written`]), with Newton's method from where the last step left
//! them, a group of devices at a time, and a cap on its steps. A
//! subcircuit is the elements it is made of where the engine plays them
//! all: an op-amp's own model, and a tube's. A model may step two, four or eight times a
//! sample, with a filter either side ([`over`]). What the engine cannot
//! play it refuses by name ([`deck::Deck::refused`]); nothing is left
//! out of a circuit silently.
//!
//! A model is not played from the audio callback but ahead of it, by as
//! much as its blocks were measured to need ([`ahead`]); one that is
//! slower than the sound has a signal's whole round worked out ahead
//! ([`round`]).
//!
//! The crate has no dependencies, no threads, no files and no clocks,
//! so it builds for `wasm32-unknown-unknown` as it is.

// Matrices are gone through by row and column, with numbers.
#![allow(clippy::needless_range_loop)]

pub mod ahead;
pub mod compile;
pub mod deck;
pub mod device;
pub mod ends;
pub mod linear;
pub mod model;
pub mod over;
pub mod round;
pub mod runtime;
pub mod split;
pub mod written;

pub use ahead::{DEEPEST, Pace};
pub use compile::{Knob, Wanted, compile};
pub use deck::{Card, Cut, Deck, Element, Hints};
pub use device::{Device, Part};
pub use ends::{CEILING, Ends, Seen};
pub use model::{Compiled, Control, KNOBS, LARGEST, Law, OVER, Taper};
pub use round::{Heard, Plan};
pub use runtime::{CAP, Runtime, Solved, WITHIN};
pub use split::{Split, propose};
pub use written::{Term, Written};
