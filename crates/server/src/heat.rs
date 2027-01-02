//! The heat of a project's parts: derived from its circuit, the parts
//! catalogue and what runs found (`daudio_core::heat`), with what the
//! project keeps for it in `heat.json`. Only this module writes that
//! file. It runs nothing itself: the watts are read out of the reports
//! of the analyses `op` and `dissipation`.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;

use daudio_core::analysis::{Analysis, Kind};
use daudio_core::circuit::Circuit;
use daudio_core::heat::{FILE, Heat, HeatOp, Kept, Under, derive};
use daudio_core::parts::Part;
use daudio_core::results::OperatingPoint;

use crate::circuits::write_whole;
use crate::sim::report::Report;

/// Why what is kept about heat was not changed, or not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeatError {
    Refused(String),
    Io(String),
}

impl HeatError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for HeatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(problem) | Self::Io(problem) => write!(f, "{problem}"),
        }
    }
}

impl std::error::Error for HeatError {}

/// What a project keeps about heat. No file is nothing.
pub fn kept(directory: &Path) -> Result<Kept, HeatError> {
    let file = directory.join(FILE);
    match fs::read_to_string(&file) {
        Ok(text) => Kept::from_json(&text)
            .map_err(|problem| HeatError::Io(format!("{}: {problem}", file.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
        Err(error) => Err(HeatError::Io(format!("{}: {error}", file.display()))),
    }
}

/// What is kept after these changes, all of them or none, and what each
/// did. Nothing is written.
pub fn changed(
    had: &Kept,
    circuit: &Circuit,
    catalogue: &[Part],
    ops: &[HeatOp],
) -> Result<(Kept, Vec<String>), HeatError> {
    let mut now = had.clone();
    let mut said = Vec::new();
    for (at, op) in ops.iter().enumerate() {
        let (next, did) = now.changed_by(circuit, catalogue, op).map_err(|problem| {
            HeatError::Refused(if ops.len() == 1 {
                problem
            } else {
                format!("change {}: {problem}; nothing was changed", at + 1)
            })
        })?;
        now = next;
        said.push(did);
    }
    Ok((now, said))
}

/// Changes what a project keeps, all of the operations or none, and says
/// what each did. Nothing is written when nothing is different, and no
/// file is made to hold nothing.
pub fn edit(
    directory: &Path,
    circuit: &Circuit,
    catalogue: &[Part],
    ops: &[HeatOp],
) -> Result<Vec<String>, HeatError> {
    if ops.is_empty() {
        return Err(HeatError::Refused("no change was given".to_owned()));
    }
    let had = kept(directory)?;
    let (now, said) = changed(&had, circuit, catalogue, ops)?;
    let file = directory.join(FILE);
    if now != had && !(now.is_empty() && !file.exists()) {
        write_whole(&file, &now.to_json())
            .map_err(|error| HeatError::Io(format!("{}: {error}", file.display())))?;
    }
    Ok(said)
}

/// The analysis that finds dissipation under the signal that is kept;
/// none where no signal is.
pub fn analysis(kept: &Kept) -> Option<Analysis> {
    let signal = kept.signal.clone()?;
    let mut analysis = Analysis::new("heat", Kind::Dissipation);
    analysis.signal = Some(signal);
    if !kept.levels.is_empty() {
        analysis.levels = Some(kept.levels.clone());
    }
    Some(analysis)
}

/// What each component dissipates under signal, out of a `dissipation`
/// report; none if it is not one.
pub fn under(report: &Report) -> Option<BTreeMap<String, Under>> {
    if report.kind != Kind::Dissipation {
        return None;
    }
    let table = report.table("dissipation")?;
    let (most, at) = (table.column("most")?, table.column("at")?);
    Some(
        table
            .rows
            .iter()
            .zip(most.iter().zip(at))
            .filter(|(_, (power, level))| power.is_finite() && level.is_finite())
            .map(|(reference, (power, level))| {
                (
                    reference.clone(),
                    Under {
                        power: *power,
                        level: *level,
                    },
                )
            })
            .collect(),
    )
}

/// The least and the most each net was at under signal, out of a
/// `dissipation` report; nothing if it is not one, or is one from
/// before nets were watched.
pub fn swings(report: &Report) -> BTreeMap<String, [f64; 2]> {
    if report.kind != Kind::Dissipation {
        return BTreeMap::new();
    }
    let Some((table, least, most)) = report
        .table("swing")
        .and_then(|table| Some((table, table.column("least")?, table.column("most")?)))
    else {
        return BTreeMap::new();
    };
    table
        .rows
        .iter()
        .zip(least.iter().zip(most))
        .filter(|(_, (least, most))| least.is_finite() && most.is_finite() && least <= most)
        .map(|(net, (least, most))| (net.clone(), [*least, *most]))
        .collect()
}

/// The heat of a circuit's parts, from what its runs found.
pub fn of(
    circuit: &Circuit,
    catalogue: &[Part],
    kept: &Kept,
    rest: &OperatingPoint,
    under_signal: Option<&Report>,
) -> Heat {
    let found = under_signal.and_then(under);
    derive(circuit, catalogue, kept, rest, found.as_ref())
}

/// Heat on the project's board and in its box, from the heat of its
/// parts: none where it has neither.
pub fn thermal(
    directory: &Path,
    circuit: &Circuit,
    catalogue: &[Part],
    kept: &Kept,
    heat: &Heat,
) -> Option<daudio_core::thermal::Thermal> {
    let board = crate::enclosure::board(directory);
    // An enclosure that does not read is said by its own command.
    let enclosure = crate::enclosure::kept(directory).ok();
    daudio_core::thermal::derive(
        circuit,
        catalogue,
        heat,
        kept,
        board.as_ref(),
        enclosure.as_ref(),
    )
}
