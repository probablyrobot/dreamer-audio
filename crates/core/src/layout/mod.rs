//! Laying a circuit out so that it reads well, and saying where it does
//! not: the linter, the placement helpers, the wire router and `tidy`.
//!
//! All of it works on the drawing's geometry, the boxes and pins
//! `Scene::with_geometry` gives, so what is checked and what is laid out
//! is what is drawn.

mod lint;
mod place;
mod route;
mod tidy;

pub use lint::{Finding, crossings_allowed, lint};
pub(crate) use place::place_beside;
pub(crate) use tidy::{draw, tidy, tidy_single};

pub(crate) type Box4 = [f64; 4];

pub(crate) const NOTHING: Box4 = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];

pub(crate) fn join(a: Box4, b: Box4) -> Box4 {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

pub(crate) fn grown(b: Box4, by: f64) -> Box4 {
    [b[0] - by, b[1] - by, b[2] + by, b[3] + by]
}

/// Whether two boxes share more than an edge.
pub(crate) fn overlap(a: Box4, b: Box4) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// What a key names, for a sentence: `component:R1` is `R1`, `net:vcc`
/// is `the net vcc`.
pub(crate) fn named(key: &str) -> String {
    match key.split_once(':') {
        Some(("component", name)) => name.to_owned(),
        Some((kind, name)) => format!("the {kind} {name}"),
        None => key.to_owned(),
    }
}
