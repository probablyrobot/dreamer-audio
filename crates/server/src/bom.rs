//! The bill of materials of a project: derived from its circuit, the
//! parts catalogue and a run at rest (`daudio_core::bom`), with what the
//! project keeps for it in `bom.json`. Only this module writes that file.

use std::fmt;
use std::fs;
use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::bom::{Bom, BomOp, FILE, Kept, derive};
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_core::parts::Part;
use daudio_core::results::OperatingPoint;

use crate::circuits::write_whole;
use crate::sim::Runner;
use crate::sim::analyses;

/// Why a bill of materials was not changed, or not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BomError {
    Refused(String),
    Io(String),
}

impl BomError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for BomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(problem) | Self::Io(problem) => write!(f, "{problem}"),
        }
    }
}

impl std::error::Error for BomError {}

/// What a project keeps for its bill of materials. No file is nothing.
pub fn kept(directory: &Path) -> Result<Kept, BomError> {
    let file = directory.join(FILE);
    match fs::read_to_string(&file) {
        Ok(text) => Kept::from_json(&text)
            .map_err(|problem| BomError::Io(format!("{}: {problem}", file.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
        Err(error) => Err(BomError::Io(format!("{}: {error}", file.display()))),
    }
}

/// Changes what a project keeps, all of the operations or none, and says
/// what each did. Nothing is written when nothing is different, and no
/// file is made to hold nothing.
pub fn edit(
    directory: &Path,
    circuit: &Circuit,
    catalogue: &[Part],
    ops: &[BomOp],
) -> Result<Vec<String>, BomError> {
    if ops.is_empty() {
        return Err(BomError::Refused("no change was given".to_owned()));
    }
    let had = kept(directory)?;
    let mut now = had.clone();
    let mut said = Vec::new();
    for (at, op) in ops.iter().enumerate() {
        let (next, did) = now.changed_by(circuit, catalogue, op).map_err(|problem| {
            BomError::Refused(if ops.len() == 1 {
                problem
            } else {
                format!("change {}: {problem}; nothing was changed", at + 1)
            })
        })?;
        now = next;
        said.push(did);
    }
    let file = directory.join(FILE);
    if now != had && !(now.is_empty() && !file.exists()) {
        write_whole(&file, &now.to_json())
            .map_err(|error| BomError::Io(format!("{}: {error}", file.display())))?;
    }
    Ok(said)
}

/// The bill of materials of a circuit, with what its project keeps.
pub fn of(
    directory: &Path,
    circuit: &Circuit,
    catalogue: &[Part],
    point: Option<&OperatingPoint>,
) -> Result<Bom, BomError> {
    let mut kept = kept(directory)?;
    // The box and what is on its panels are in no schematic: they are
    // lines of the bill while there is a box, and a line the project
    // keeps under the same name (to give it a price) goes before them.
    if let Ok(enclosure) = crate::enclosure::kept(directory) {
        for line in enclosure.hardware() {
            if !kept.extras.iter().any(|extra| extra.id == line.id) {
                kept.extras.push(line);
            }
        }
    }
    Ok(derive(circuit, catalogue, &kept, point))
}

/// Runs the project's analysis at rest, for what its parts must
/// withstand. Why not, in words, when it cannot be run.
pub async fn at_rest(
    runner: &Runner,
    library: &Library,
    directory: &Path,
    project: &ProjectPath,
) -> Result<OperatingPoint, String> {
    let analysis = analyses::named(directory, "op").map_err(|error| error.to_string())?;
    let report = analyses::run(
        runner,
        library,
        // The run at rest plays no sound.
        &crate::sounds::Library::starter_only(),
        directory,
        project,
        &analysis,
    )
    .await
    .map_err(|error| error.to_string())?;
    report
        .at_rest()
        .ok_or_else(|| "the analysis `op` did not give the circuit at rest".to_owned())
}

/// Says why ratings are not checked, when a run could not be made.
pub fn unmeasured(bom: &mut Bom, why: &str) {
    bom.notes
        .push(format!("the circuit could not be run at rest: {why}"));
}
