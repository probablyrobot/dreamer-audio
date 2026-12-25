//! Simulation: ngspice as a subprocess, one process per run
//! (`docs/ngspice.md`).
//!
//! `raw` reads what ngspice writes, `ngspice` writes what it reads and
//! says in our words what it complained about, and `runner` queues runs,
//! cancels them, limits their time and keeps their results.

pub mod ngspice;
pub mod raw;
pub mod runner;

pub use ngspice::{Analysis, Ngspice, PINNED, SimError, Tran, Trouble};
pub use raw::{Plot, Vector};
pub use runner::{Outcome, Request, Runner, State, Status};
