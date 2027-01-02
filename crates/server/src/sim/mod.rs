//! Simulation: ngspice as a subprocess, one process per run
//! (`docs/ngspice.md`).
//!
//! `raw` reads what ngspice writes, `ngspice` writes what it reads and
//! says in our words what it complained about, and `runner` queues runs,
//! cancels them, limits their time and keeps their results. `analyses`
//! are what a designer asks for, each made of such runs, and `report` is
//! what they answer with.

pub mod analyses;
pub mod held;
pub mod ngspice;
pub mod raw;
pub mod report;
pub mod runner;

pub use ngspice::{Analysis, Follow, Ngspice, PINNED, SimError, Tran, Trouble};
pub use raw::{Plot, Vector};
pub use report::{AtRest, Column, KEPT, Kept, Report, RunError, Table, keep, kept_of};
pub use runner::{ABANDONED, KEPT_BYTES, Outcome, Pruned, Request, Runner, State, Status, prune};
