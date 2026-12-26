//! The box a project's circuit lives in (`daudio_core::enclosure`):
//! `enclosure.json`, which only this module writes, and what is left to
//! do and wrong with it, read against the project's circuit, its board
//! and the catalogue's materials each time.

use std::fmt;
use std::fs;
use std::path::Path;

use daudio_core::board::Board;
use daudio_core::circuit::Circuit;
use daudio_core::enclosure::{Check, Enclosure, EnclosureOp, FILE};
use daudio_core::parts::Part;

use crate::boards;
use crate::circuits::write_whole;

/// Why an enclosure was not changed, or not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnclosureError {
    Refused(String),
    Io(String),
}

impl EnclosureError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for EnclosureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(problem) | Self::Io(problem) => write!(f, "{problem}"),
        }
    }
}

impl std::error::Error for EnclosureError {}

/// A project's enclosure. No file is no box yet.
pub fn kept(directory: &Path) -> Result<Enclosure, EnclosureError> {
    let file = directory.join(FILE);
    match fs::read_to_string(&file) {
        Ok(text) => Enclosure::from_json(&text)
            .map_err(|problem| EnclosureError::Io(format!("{}: {problem}", file.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Enclosure::new()),
        Err(error) => Err(EnclosureError::Io(format!("{}: {error}", file.display()))),
    }
}

/// The project's board, if it has one that reads.
pub fn board(directory: &Path) -> Option<Board> {
    boards::read(directory)
        .ok()
        .flatten()
        .map(|(_, board)| board)
}

/// The enclosure after these changes, all of them or none, and what each
/// did. Nothing is written.
pub fn changed(
    had: &Enclosure,
    circuit: &Circuit,
    board: Option<&Board>,
    catalogue: &[Part],
    ops: &[EnclosureOp],
) -> Result<(Enclosure, Vec<String>), EnclosureError> {
    let mut now = had.clone();
    let mut said = Vec::new();
    for (at, op) in ops.iter().enumerate() {
        let (next, did) = now
            .changed_by(circuit, board, catalogue, op)
            .map_err(|problem| {
                EnclosureError::Refused(if ops.len() == 1 {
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

/// Changes a project's enclosure, all of the operations or none, and
/// says what each did. Nothing is written when nothing is different.
pub fn edit(
    directory: &Path,
    circuit: &Circuit,
    catalogue: &[Part],
    ops: &[EnclosureOp],
) -> Result<Vec<String>, EnclosureError> {
    if ops.is_empty() {
        return Err(EnclosureError::Refused("no change was given".to_owned()));
    }
    let had = kept(directory)?;
    let board = board(directory);
    let (now, said) = changed(&had, circuit, board.as_ref(), catalogue, ops)?;
    let file = directory.join(FILE);
    if now != had {
        write_whole(&file, &now.to_json())
            .map_err(|error| EnclosureError::Io(format!("{}: {error}", file.display())))?;
    }
    Ok(said)
}

/// What is left to do and wrong with a project's enclosure.
pub fn check(
    directory: &Path,
    enclosure: &Enclosure,
    circuit: &Circuit,
    catalogue: &[Part],
) -> Check {
    enclosure.check(circuit, board(directory).as_ref(), catalogue)
}
