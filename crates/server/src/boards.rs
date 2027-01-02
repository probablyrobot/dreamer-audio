//! A project's board file: the one place it is written.
//!
//! `board.json` lies beside the circuit it is for. It is made by
//! [`start`] and changed by [`edit`], which read the circuit and the
//! parts catalogue each time, apply typed operations all or none, and
//! replace the file in one step. Nothing here changes a circuit.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use daudio_core::board::{
    self, Airwire, Board, BoardOp, Left, OffWire, OpError, PadAt, Point, Problem,
};
use daudio_core::circuit::Circuit;
use daudio_core::parts::Part;
use daudio_core::results::OperatingPoint;
use serde::Serialize;

use crate::circuits::write_whole;

#[derive(Debug)]
pub enum BoardError {
    Io(io::Error),
    /// The board file is not one.
    Unreadable(String),
    /// The project's circuit cannot be read, and a board is of a circuit.
    Circuit(String),
    /// The project has no board yet.
    Missing,
    /// It has one already.
    Exists,
    Refused(OpError),
}

impl BoardError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "io",
            Self::Unreadable(_) => "unreadable",
            Self::Circuit(_) => "circuit",
            Self::Missing => "no_board",
            Self::Exists => "exists",
            Self::Refused(_) => "refused",
        }
    }
}

impl fmt::Display for BoardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Unreadable(why) => write!(f, "the board file cannot be read: {why}"),
            Self::Circuit(why) => write!(
                f,
                "the project's circuit cannot be read, and a board is of its circuit: {why}"
            ),
            Self::Missing => write!(
                f,
                "the project has no board yet: `daudio board new` starts one from its circuit"
            ),
            Self::Exists => write!(
                f,
                "the project has a board already; `daudio board fill` gives new parts their \
                 footprints"
            ),
            Self::Refused(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for BoardError {}

impl From<io::Error> for BoardError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// A project's board with everything that is worked out of it and its
/// circuit: for a page, a command and the agent alike.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub board: Board,
    /// What is wrong with the file itself.
    pub problems: Vec<Problem>,
    /// What is left to do before the board is its circuit.
    pub left: Vec<Left>,
    /// Every pad of what has a place, with its net.
    pub pads: Vec<PadAt>,
    /// The connections still to make, as lines to draw.
    pub airwires: Vec<Airwire>,
    /// Where the wire of each pin of what is off the board goes.
    pub wires: Vec<OffWire>,
    /// What is off the board, in words; empty where nothing is.
    pub off: String,
    /// The board in words.
    pub summary: String,
}

impl View {
    pub fn of(board: Board, circuit: &Circuit, catalogue: &[Part]) -> Self {
        Self {
            problems: board.problems(),
            left: board.left(circuit, catalogue),
            pads: board.pads(circuit, catalogue),
            airwires: board.airwires(circuit, catalogue),
            wires: board.off_wires(circuit),
            off: board.off_text(circuit),
            summary: board.summary(circuit, catalogue),
            board,
        }
    }
}

/// What a change did.
#[derive(Debug, Clone, Serialize)]
pub struct Edited {
    /// What each operation changed, in words.
    pub changes: Vec<String>,
    /// Whether the file is other than it was.
    pub changed: bool,
    #[serde(flatten)]
    pub view: View,
}

/// A project's circuit, for its board.
pub fn circuit(directory: &Path) -> Result<Circuit, BoardError> {
    let text = fs::read_to_string(directory.join(crate::projects::CIRCUIT_FILE))
        .map_err(|error| BoardError::Circuit(error.to_string()))?;
    Circuit::from_json(&text).map_err(|error| BoardError::Circuit(error.to_string()))
}

/// A project's board as its file has it, with the file's text; none if
/// it has no board yet.
pub fn read(directory: &Path) -> Result<Option<(String, Board)>, BoardError> {
    let text = match fs::read_to_string(directory.join(board::FILE)) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let board =
        Board::from_json(&text).map_err(|error| BoardError::Unreadable(error.to_string()))?;
    Ok(Some((text, board)))
}

/// A project's board and what is worked out of it.
pub fn view(directory: &Path, catalogue: &[Part]) -> Result<View, BoardError> {
    let (_, board) = read(directory)?.ok_or(BoardError::Missing)?;
    Ok(View::of(board, &circuit(directory)?, catalogue))
}

/// What is said with a change that would have taken the circuit's run
/// at rest and had none: what was done without it, and why there was
/// none.
pub fn without_a_run(why: &str) -> String {
    // On one line, whatever the reason was written on.
    let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "the circuit was not run at rest ({why}): a part with no rating on record has the usual \
         footprint of its kind, and what was routed has the rule set's widths and clearance; \
         `daudio board faults` holds both to a run"
    )
}

/// Starts a project's board from its circuit: every part with its usual
/// footprint, a pad for each port and for the ground, and a rectangle of
/// `size` for its edge if one is given.
pub fn start(
    directory: &Path,
    catalogue: &[Part],
    size: Option<Point>,
) -> Result<Edited, BoardError> {
    start_at(directory, catalogue, size, None)
}

/// Starts a project's board where the circuit's run at rest is known: a
/// part with no rating on record is sized by what the run found.
pub fn start_at(
    directory: &Path,
    catalogue: &[Part],
    size: Option<Point>,
    rest: Option<&OperatingPoint>,
) -> Result<Edited, BoardError> {
    if read(directory)?.is_some() {
        return Err(BoardError::Exists);
    }
    let circuit = circuit(directory)?;
    let (mut board, mut changes) =
        Board::started_at(&circuit, catalogue, rest).map_err(BoardError::Refused)?;
    if let Some([width, height]) = size {
        let outline = BoardOp::Outline {
            points: vec![[0, 0], [width, 0], [width, height], [0, height]],
        };
        let (with, said) = board
            .changed_by(&[outline], &circuit, catalogue)
            .map_err(BoardError::Refused)?;
        board = with;
        changes.extend(said);
    }
    write_whole(&directory.join(board::FILE), &board.to_json())?;
    Ok(Edited {
        changes,
        changed: true,
        view: View::of(board, &circuit, catalogue),
    })
}

/// Whether an operation asks for the room of the project's own box.
fn is_own_box(op: &BoardOp) -> bool {
    matches!(op, BoardOp::Enclosure { name: Some(name) } if name.eq_ignore_ascii_case("project"))
}

/// Makes these changes to a project's board, all or none.
pub fn edit(directory: &Path, catalogue: &[Part], ops: &[BoardOp]) -> Result<Edited, BoardError> {
    edit_at(directory, catalogue, ops, None)
}

/// Makes these changes where the circuit's run at rest is known: what
/// sizes a part and what looks for a track's way follow it
/// (`Board::changed_by_at`). The run is given; nothing is run here.
pub fn edit_at(
    directory: &Path,
    catalogue: &[Part],
    ops: &[BoardOp],
    rest: Option<&OperatingPoint>,
) -> Result<Edited, BoardError> {
    let (before, board) = read(directory)?.ok_or(BoardError::Missing)?;
    let circuit = circuit(directory)?;
    // `enclosure project` is the project's own box: the board takes the
    // room it leaves under its top as its outline, and the box is told
    // where that is.
    let mut room = None;
    let mut own = Vec::new();
    let ops: &[BoardOp] = if let Some(index) = ops.iter().position(is_own_box) {
        let refused = |message: String| {
            BoardError::Refused(daudio_core::board::OpError {
                index: index + 1,
                op: "enclosure",
                message,
            })
        };
        let found =
            crate::enclosure::kept(directory).map_err(|problem| refused(problem.to_string()))?;
        if found.shape.is_none() {
            return Err(refused(
                "the project has no box yet, so there is no room to take: `daudio enclosure \
                 box` chooses or sizes one"
                    .to_owned(),
            ));
        }
        let Some(found) = found.board_room(Some(&board)) else {
            return Err(refused(format!(
                "the project's box leaves no room of {} under its top that nothing on a panel \
                 reaches into",
                board::said(10_000)
            )));
        };
        // To the half millimetre under: a board is not cut finer.
        let [wide, long] = found.size.map(|size| size - size % 500);
        for op in ops {
            own.push(if is_own_box(op) {
                BoardOp::Outline {
                    points: vec![[0, 0], [wide, 0], [wide, long], [0, long]],
                }
            } else {
                op.clone()
            });
        }
        room = Some(found);
        &own
    } else {
        ops
    };
    let (changed, mut changes) = board
        .changed_by_at(ops, &circuit, catalogue, rest)
        .map_err(BoardError::Refused)?;
    let after = changed.to_json();
    // A change that changes nothing writes nothing.
    if after != before {
        write_whole(&directory.join(board::FILE), &after)?;
    }
    if let Some(room) = room {
        changes.push(format!(
            "that is the room the project's box leaves under its top, inside its walls and \
             clear of what is on its panels, for a board {} under the top whose parts stand \
             {} from it, taken down to the half millimetre{}{}; a smaller board is `outline` \
             with its own size",
            board::said(room.under),
            board::said(room.tall),
            daudio_core::enclosure::above_said(&room.above, room.under),
            if changed.enclosure.is_some() {
                ". The board is still laid out for a standard box's face: `enclosure none` \
                 takes that away"
            } else {
                ""
            }
        ));
        let place = daudio_core::enclosure::EnclosureOp::Board {
            at: Some(room.at),
            under: None,
            tall: None,
        };
        match crate::enclosure::edit(directory, &circuit, catalogue, &[place]) {
            Ok(said) => changes.extend(said.into_iter().map(|said| format!("in the box, {said}"))),
            Err(problem) => changes.push(format!(
                "the box was not told where the board sits ({problem}): it is {} from the \
                 left and {} from the back",
                board::said(room.at[0]),
                board::said(room.at[1])
            )),
        }
    }
    Ok(Edited {
        changes,
        changed: after != before,
        view: View::of(changed, &circuit, catalogue),
    })
}
