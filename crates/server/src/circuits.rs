//! Changing a project's circuit file: read, change, check, write.
//!
//! The file is replaced in one step, so a reader never sees half of one.
//! The backend remembers what each change replaced, for undo, until it
//! stops; git is the history beyond that.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::circuit::{Circuit, CircuitOp, OpError, Problem};

/// How many changes of one project can be undone.
const REMEMBERED: usize = 200;

/// What a change did.
#[derive(Debug, Clone, PartialEq)]
pub struct Edited {
    /// One sentence for each operation.
    pub changes: Vec<String>,
    /// What the checks say about the circuit as it now is.
    pub problems: Vec<Problem>,
    /// The file before and after.
    pub before: String,
    pub after: String,
}

#[derive(Debug)]
pub enum EditError {
    Io(io::Error),
    /// The file as it stands is not a circuit.
    Unreadable(String),
    /// An operation could not be carried out.
    Refused(OpError),
    /// Asked to be strict, and the change would add these problems.
    Problems(Vec<Problem>),
    /// Nothing to undo or redo, or the file changed in between.
    History(String),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Unreadable(why) => write!(f, "the circuit cannot be read: {why}"),
            Self::Refused(error) => write!(f, "{error}"),
            Self::Problems(problems) => {
                let listed: Vec<String> = problems.iter().map(ToString::to_string).collect();
                write!(
                    f,
                    "the change would leave the circuit with {}: {}; nothing was changed",
                    if problems.len() == 1 {
                        "a new problem"
                    } else {
                        "new problems"
                    },
                    listed.join("; ")
                )
            }
            Self::History(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for EditError {}

impl From<io::Error> for EditError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl EditError {
    /// A short name for the error, for a program.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "io",
            Self::Unreadable(_) => "unreadable",
            Self::Refused(_) => "refused",
            Self::Problems(_) => "problems",
            Self::History(_) => "history",
        }
    }
}

/// Replaces a file's content in one step: a reader sees the old file or
/// the new one, never part of either.
pub fn write_whole(file: &Path, text: &str) -> io::Result<()> {
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let beside = file.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let written = (|| {
        let mut new = fs::File::create(&beside)?;
        new.write_all(text.as_bytes())?;
        new.sync_all()?;
        fs::rename(&beside, file)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&beside);
    }
    written
}

pub fn read(file: &Path) -> Result<(String, Circuit), EditError> {
    let text = fs::read_to_string(file)?;
    let circuit =
        Circuit::from_json(&text).map_err(|error| EditError::Unreadable(error.to_string()))?;
    Ok((text, circuit))
}

/// Makes these changes to a circuit file, all or none. With `strict`, a
/// change that adds a problem the circuit did not have is refused too.
pub fn edit(file: &Path, ops: &[CircuitOp], strict: bool) -> Result<Edited, EditError> {
    let (before, circuit) = read(file)?;
    let (changed, changes) = circuit.changed_by(ops).map_err(EditError::Refused)?;
    let problems = changed.problems();
    if strict {
        let had = circuit.problems();
        let new: Vec<Problem> = problems
            .iter()
            .filter(|problem| !had.contains(problem))
            .cloned()
            .collect();
        if !new.is_empty() {
            return Err(EditError::Problems(new));
        }
    }
    let after = changed.to_json();
    // A change that changes nothing writes nothing.
    if after != before {
        write_whole(file, &after)?;
    }
    Ok(Edited {
        changes,
        problems,
        before,
        after,
    })
}

struct Step {
    before: String,
    after: String,
    changes: Vec<String>,
}

#[derive(Default)]
struct Steps {
    done: Vec<Step>,
    undone: Vec<Step>,
}

/// What can be undone and redone, by project.
#[derive(Default)]
pub struct History {
    projects: BTreeMap<ProjectPath, Steps>,
}

impl History {
    /// Remembers a change that was made. What was undone before it can no
    /// longer be redone.
    pub fn made(&mut self, project: &ProjectPath, edited: &Edited) {
        if edited.before == edited.after {
            return;
        }
        let steps = self.projects.entry(project.clone()).or_default();
        steps.undone.clear();
        steps.done.push(Step {
            before: edited.before.clone(),
            after: edited.after.clone(),
            changes: edited.changes.clone(),
        });
        if steps.done.len() > REMEMBERED {
            steps.done.remove(0);
        }
    }

    /// Takes the last change back, or with `again` makes the last one
    /// taken back again. Refused if the file is not as that change left
    /// it: something else wrote it since, and that would be lost.
    pub fn step(
        &mut self,
        project: &ProjectPath,
        file: &Path,
        again: bool,
    ) -> Result<Edited, EditError> {
        let word = if again { "redo" } else { "undo" };
        let steps = self.projects.entry(project.clone()).or_default();
        let (from, to) = if again {
            (&mut steps.undone, &mut steps.done)
        } else {
            (&mut steps.done, &mut steps.undone)
        };
        let Some(step) = from.last() else {
            return Err(EditError::History(format!("there is nothing to {word}")));
        };
        let now = fs::read_to_string(file)?;
        let (expected, wanted) = if again {
            (&step.before, &step.after)
        } else {
            (&step.after, &step.before)
        };
        if now != *expected {
            return Err(EditError::History(format!(
                "the circuit file was changed by something else since; to {word} now would \
                 lose that. Nothing was changed"
            )));
        }
        write_whole(file, wanted)?;
        let edited = Edited {
            changes: step.changes.clone(),
            problems: Circuit::from_json(wanted).map_or_else(|_| Vec::new(), |c| c.problems()),
            before: now,
            after: wanted.clone(),
        };
        let step = from.pop().expect("the step looked at");
        to.push(step);
        Ok(edited)
    }
}
