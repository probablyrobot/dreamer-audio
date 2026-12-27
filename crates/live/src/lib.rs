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
//! This stage is linear: resistors, capacitors, inductors, sources,
//! ideal op-amps, potentiometers and switches. What it cannot play it
//! refuses by name ([`deck::Deck::refused`]); nothing is left out of a
//! circuit silently.
//!
//! The crate has no dependencies, no threads, no files and no clocks,
//! so it builds for `wasm32-unknown-unknown` as it is.

// Matrices are gone through by row and column, with numbers.
#![allow(clippy::needless_range_loop)]

pub mod compile;
pub mod deck;
pub mod linear;
pub mod model;
pub mod runtime;

pub use compile::{Knob, Wanted, compile};
pub use deck::{Deck, Element, Hints};
pub use model::{Compiled, Control, Law, Taper};
pub use runtime::Runtime;
