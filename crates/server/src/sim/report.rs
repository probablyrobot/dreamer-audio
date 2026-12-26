//! What an analysis answers with: a few lines to read, and the numbers.

use std::fmt;

use daudio_core::ProjectPath;
use daudio_core::analysis::Kind;
use daudio_core::results::{OperatingPoint, Reading, Warning};
use serde::{Deserialize, Serialize};

use super::SimError;

/// Numbers with gaps: a value that is not a number is written as `null`,
/// which JSON has and "not a number" is not.
mod gaps {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(values: &[f64], serializer: S) -> Result<S::Ok, S::Error> {
        let written: Vec<Option<f64>> = values
            .iter()
            .map(|value| value.is_finite().then_some(*value))
            .collect();
        written.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<f64>, D::Error> {
        let read = Vec::<Option<f64>>::deserialize(deserializer)?;
        Ok(read
            .into_iter()
            .map(|value| value.unwrap_or(f64::NAN))
            .collect())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    /// `V`, `A`, `W`, `Hz`, `dB`, `deg`, `ohm`, `s`, `V/rtHz`.
    pub unit: String,
    #[serde(with = "gaps")]
    pub values: Vec<f64>,
}

impl Column {
    pub fn new(name: &str, unit: &str, values: Vec<f64>) -> Self {
        Self {
            name: name.to_owned(),
            unit: unit.to_owned(),
            values,
        }
    }
}

/// Columns of the same length. `rows` names each row where rows are
/// things (nets, components) and not points of a sweep.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Table {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<String>,
    pub columns: Vec<Column>,
}

impl Table {
    pub fn column(&self, name: &str) -> Option<&[f64]> {
        self.columns
            .iter()
            .find(|column| column.name == name)
            .map(|column| column.values.as_slice())
    }

    /// A value by the names of its row and column.
    pub fn value(&self, row: &str, column: &str) -> Option<f64> {
        let at = self.rows.iter().position(|name| name == row)?;
        self.column(column)?.get(at).copied()
    }

    /// As text to read: a line of names, then a line for each row, and
    /// of more rows than `most` only that many, evenly spread, the last
    /// among them.
    pub fn text(&self, most: usize) -> String {
        let length = self
            .columns
            .iter()
            .map(|column| column.values.len())
            .max()
            .unwrap_or(0)
            .max(self.rows.len());
        let most = most.max(2);
        let shown: Vec<usize> = if length <= most {
            (0..length).collect()
        } else {
            (0..most).map(|n| n * (length - 1) / (most - 1)).collect()
        };
        let mut text = format!("{}:", self.name);
        if shown.len() < length {
            text.push_str(&format!(" {} of {length} rows", shown.len()));
        }
        text.push('\n');
        let mut names: Vec<String> = Vec::new();
        if !self.rows.is_empty() {
            names.push("name".to_owned());
        }
        names.extend(self.columns.iter().map(|column| {
            if column.unit.is_empty() {
                column.name.clone()
            } else {
                format!("{} ({})", column.name, column.unit)
            }
        }));
        text.push_str(&names.join("\t"));
        text.push('\n');
        for row in shown {
            let mut cells: Vec<String> = Vec::new();
            if !self.rows.is_empty() {
                cells.push(self.rows.get(row).cloned().unwrap_or_default());
            }
            for column in &self.columns {
                cells.push(match column.values.get(row) {
                    Some(value) if value.is_finite() => format!("{value:.4e}"),
                    _ => "-".to_owned(),
                });
            }
            text.push_str(&cells.join("\t"));
            text.push('\n');
        }
        text
    }

    /// As comma-separated text: a line of names, then a line for each
    /// row.
    pub fn csv(&self) -> String {
        let mut text = String::new();
        let mut names: Vec<String> = Vec::new();
        if !self.rows.is_empty() {
            names.push("name".to_owned());
        }
        names.extend(self.columns.iter().map(|column| {
            if column.unit.is_empty() {
                column.name.clone()
            } else {
                format!("{} ({})", column.name, column.unit)
            }
        }));
        text.push_str(&names.join(","));
        text.push('\n');
        let length = self
            .columns
            .iter()
            .map(|c| c.values.len())
            .max()
            .unwrap_or(0);
        for row in 0..length.max(self.rows.len()) {
            let mut cells: Vec<String> = Vec::new();
            if !self.rows.is_empty() {
                cells.push(self.rows.get(row).cloned().unwrap_or_default());
            }
            for column in &self.columns {
                cells.push(match column.values.get(row) {
                    Some(value) if value.is_finite() => number(*value),
                    _ => String::new(),
                });
            }
            text.push_str(&cells.join(","));
            text.push('\n');
        }
        text
    }
}

/// Sound a render wrote into the cache: 32-bit floating point, one
/// channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rendered {
    /// The setting of a sweep it is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// The clip that was played, in the project's `audio/`, or what the
    /// generator was set to, in words.
    pub clip: String,
    /// The clip as it went in: the source's own voltage, at the same rate
    /// and length as what came out.
    pub input: String,
    /// What came out, through the cabinet if there is one.
    pub output: String,
    /// What came out before the cabinet, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dry: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cabinet: Option<String>,
    /// Samples a second.
    pub rate: u32,
    pub seconds: f64,
    /// The voltage a full-scale sample of `input` stands for.
    pub full_scale: f64,
    /// The voltage a full-scale sample of what came out stands for.
    pub output_full_scale: f64,
}

/// The answer to one analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub project: ProjectPath,
    /// The analysis's name.
    pub name: String,
    pub kind: Kind,
    /// What it found, a line for each thing worth saying.
    pub summary: Vec<String>,
    /// What a reader of the numbers should know about how they were got.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// What at rest is likely a mistake: a transistor saturated or cut
    /// off, an op-amp's output at a rail.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
    pub tables: Vec<Table>,
    /// The sound a render wrote: one for each setting of a sweep.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio: Vec<Rendered>,
    /// Whether every run behind it was kept from before.
    pub cached: bool,
    pub seconds: f64,
}

impl Report {
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.tables.iter().find(|table| table.name == name)
    }

    /// The summary as text: what was run, then its lines.
    pub fn text(&self) -> String {
        let mut text = format!("{}, {}: {}", self.project, self.name, self.kind.phrase());
        if self.cached {
            text.push_str(" (kept from an earlier run)");
        }
        text.push('\n');
        for line in &self.summary {
            text.push_str(line);
            text.push('\n');
        }
        for warning in &self.warnings {
            text.push_str(&format!("warning: {}\n", warning.message));
        }
        for note in &self.notes {
            text.push_str(&format!("note: {note}\n"));
        }
        text
    }

    /// The circuit at rest, if this is what one operating point found:
    /// not a sweep of them, and not another kind of analysis.
    pub fn at_rest(&self) -> Option<OperatingPoint> {
        if self.kind != Kind::Op {
            return None;
        }
        let nets = self.table("nets")?;
        let volts = nets.column("voltage")?;
        let mut point = OperatingPoint {
            nets: nets
                .rows
                .iter()
                .cloned()
                .zip(volts.iter().copied())
                .collect(),
            ..OperatingPoint::default()
        };
        if let Some(components) = self.table("components") {
            let known = |column: &str, row: usize| {
                components
                    .column(column)
                    .and_then(|values| values.get(row).copied())
                    .filter(|value| value.is_finite())
            };
            for (row, reference) in components.rows.iter().enumerate() {
                point.components.insert(
                    reference.clone(),
                    Reading {
                        current: known("current", row),
                        power: known("power", row),
                    },
                );
            }
        }
        Some(point)
    }
}

/// A report the backend keeps for the analysis pane, until it stops or
/// newer ones push it out.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Kept {
    /// Counted from one; a project's go on from the ones it had when a
    /// backend last ran.
    pub id: u64,
    /// When it ran, in milliseconds since 1970.
    pub at: u64,
    /// The hash of the netlist of the circuit it ran on; none when the
    /// circuit had no netlist to speak of.
    pub stamp: Option<String>,
    /// The sine it drove the circuit with, where it drove it with one:
    /// its frequency in hertz and its amplitude in volts.
    pub sine: Option<(f64, f64)>,
    /// The settings it was made with, so that it can be made again as it
    /// was: none for one kept before they were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<daudio_core::analysis::Analysis>,
    pub report: Report,
}

/// How many reports are kept for a project.
pub const KEPT: usize = 16;

/// Where a project's kept reports are in the cache: a directory named
/// by the hash of the project's path, a file for each report. They are
/// what the analysis pane shows after the backend has started again;
/// like everything in the cache they can be made again, and losing them
/// loses nothing of a project.
fn kept_dir(cache: &std::path::Path, project: &ProjectPath) -> std::path::PathBuf {
    use sha2::{Digest, Sha256};
    let hash: String = Sha256::digest(project.to_string().as_bytes())
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    cache.join("runs").join(hash)
}

/// Writes one kept report into the cache and takes away those that are
/// kept no longer. A cache that cannot be written is not an error: the
/// report is still held in memory.
pub fn keep(cache: &std::path::Path, project: &ProjectPath, one: &Kept, still: &[u64]) {
    let directory = kept_dir(cache, project);
    if std::fs::create_dir_all(&directory).is_err() {
        return;
    }
    if let Ok(text) = serde_json::to_vec(one) {
        let part = directory.join(format!("{}.part", one.id));
        if std::fs::write(&part, text).is_ok() {
            let _ = std::fs::rename(&part, directory.join(format!("{}.json", one.id)));
        }
    }
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let id = name
            .to_str()
            .and_then(|name| name.strip_suffix(".json"))
            .and_then(|id| id.parse::<u64>().ok());
        if id.is_none_or(|id| !still.contains(&id)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The reports the cache has of a project, oldest first: at most
/// [`KEPT`], and only those that read back as a report of this project.
pub fn kept_of(cache: &std::path::Path, project: &ProjectPath) -> Vec<Kept> {
    let Ok(entries) = std::fs::read_dir(kept_dir(cache, project)) else {
        return Vec::new();
    };
    let mut kept: Vec<Kept> = entries
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|end| end == "json"))
        .filter_map(|entry| std::fs::read(entry.path()).ok())
        .filter_map(|bytes| serde_json::from_slice::<Kept>(&bytes).ok())
        .filter(|kept| &kept.report.project == project)
        .collect();
    kept.sort_by_key(|kept| kept.id);
    kept.dedup_by_key(|kept| kept.id);
    let extra = kept.len().saturating_sub(KEPT);
    kept.drain(..extra);
    kept
}

/// What a run found of a project's circuit at rest, kept for the drawing
/// until the backend stops or another run finds it again.
#[derive(Debug, Clone)]
pub struct AtRest {
    /// The analysis's name.
    pub name: String,
    /// What it held the controls at, where it held any: `drive at 0.5`.
    pub with: Vec<String>,
    /// When it ran, in milliseconds since 1970.
    pub at: u64,
    /// The netlist of the circuit it ran on, as a hash: the circuit has
    /// changed since when its netlist is no longer this one. Moving a
    /// part on the drawing changes nothing that was measured.
    pub stamp: String,
    pub point: OperatingPoint,
    pub warnings: Vec<Warning>,
    /// What each component dissipates under signal, where a
    /// `dissipation` has run on the same circuit since.
    pub under: Option<std::collections::BTreeMap<String, daudio_core::heat::Under>>,
}

/// Why an analysis gave no report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// There is no analysis of that name; what to say of it.
    Unknown(String),
    /// The settings cannot be: a line for each reason.
    Settings(Vec<String>),
    /// The circuit cannot be simulated: a line for each reason.
    Circuit(Vec<String>),
    Sim(SimError),
    Io(String),
}

impl RunError {
    /// A name for it that a program can test.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unknown(_) => "no_such_analysis",
            Self::Settings(_) => "settings",
            Self::Circuit(_) => "cannot_simulate",
            Self::Sim(SimError::Missing(_)) => "no_ngspice",
            Self::Sim(SimError::Cancelled) => "cancelled",
            Self::Sim(SimError::TimedOut(_)) => "timed_out",
            Self::Sim(_) => "simulation",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(message) => write!(f, "{message}"),
            Self::Settings(problems) => write!(f, "{}", problems.join("\n")),
            Self::Circuit(problems) => {
                write!(
                    f,
                    "the circuit cannot be simulated:\n{}",
                    problems.join("\n")
                )
            }
            Self::Sim(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for RunError {}

impl From<SimError> for RunError {
    fn from(error: SimError) -> Self {
        Self::Sim(error)
    }
}

/// A number to nine digits, without the noise of the last ones:
/// `4.5e-3`, not `4.5000000000000005e-3`.
fn number(value: f64) -> String {
    let written = format!("{value:.8e}");
    match written.split_once('e') {
        Some((digits, power)) if digits.contains('.') => {
            let digits = digits.trim_end_matches('0').trim_end_matches('.');
            format!("{digits}e{power}")
        }
        _ => written,
    }
}

pub use daudio_core::results::eng;

/// A level in decibels: `+20.1 dB`, `-3.0 dB`.
pub fn db(value: f64) -> String {
    if value.is_finite() {
        format!("{value:+.1} dB")
    } else {
        "? dB".to_owned()
    }
}

/// A ratio as a percentage with three figures: `2.31 %`, `0.0042 %`.
pub fn percent(ratio: f64) -> String {
    let percent = ratio * 100.0;
    if !percent.is_finite() {
        return "? %".to_owned();
    }
    let digits = match percent.abs() {
        p if p >= 100.0 => 0,
        p if p >= 10.0 => 1,
        p if p >= 1.0 => 2,
        p if p >= 0.1 => 3,
        p if p >= 0.01 => 4,
        _ => 5,
    };
    format!("{percent:.digits$} %")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_written_as_an_engineer_would() {
        assert_eq!(eng(0.0047, "V"), "4.70 mV");
        assert_eq!(eng(22_000.0, "Hz"), "22.0 kHz");
        assert_eq!(eng(-0.52e-3, "A"), "-520 µA");
        assert_eq!(eng(9.0, "V"), "9.00 V");
        assert_eq!(eng(0.9996, "V"), "1.00 V");
        assert_eq!(eng(470_000.0, "Ω"), "470 kΩ");
        assert_eq!(eng(0.0, "V"), "0 V");
        assert_eq!(eng(3e-17, "A"), "0.03 fA");
        // What a solver leaves of nothing is nothing, and has no sign.
        assert_eq!(eng(-2e-18, "V"), "0 V");
        assert_eq!(eng(f64::NAN, "V"), "? V");
        assert_eq!(db(20.06), "+20.1 dB");
        assert_eq!(db(-3.0), "-3.0 dB");
        assert_eq!(percent(0.0231), "2.31 %");
        assert_eq!(percent(0.000_042), "0.00420 %");
        assert_eq!(percent(0.5), "50.0 %");
    }

    #[test]
    fn a_table_goes_to_json_and_back_with_its_gaps() {
        let table = Table {
            name: "components".to_owned(),
            rows: vec!["R1".to_owned(), "U1a".to_owned()],
            columns: vec![
                Column::new("current", "A", vec![1e-3, f64::NAN]),
                Column::new("power", "W", vec![1e-3, 2.5e-3]),
            ],
        };
        let json = serde_json::to_string(&table).unwrap();
        assert!(json.contains("[0.001,null]"), "{json}");
        let back: Table = serde_json::from_str(&json).unwrap();
        assert_eq!(back.value("R1", "current"), Some(1e-3));
        assert!(back.value("U1a", "current").unwrap().is_nan());
        assert_eq!(back.value("U1a", "power"), Some(2.5e-3));
        assert_eq!(back.value("R9", "power"), None);
        assert_eq!(
            table.csv(),
            "name,current (A),power (W)\nR1,1e-3,1e-3\nU1a,,2.5e-3\n"
        );
        assert_eq!(
            table.text(10),
            "components:\nname\tcurrent (A)\tpower (W)\nR1\t1.0000e-3\t1.0000e-3\n\
             U1a\t-\t2.5000e-3\n"
        );
        let long = Table {
            name: "sweep".to_owned(),
            rows: Vec::new(),
            columns: vec![Column::new("in", "V", (0..101).map(f64::from).collect())],
        };
        assert_eq!(
            long.text(3),
            "sweep: 3 of 101 rows\nin (V)\n0.0000e0\n5.0000e1\n1.0000e2\n"
        );
    }
}

#[cfg(test)]
mod kept_tests {
    use super::*;

    fn one(project: &ProjectPath, id: u64) -> Kept {
        Kept {
            id,
            at: 1_000 + id,
            stamp: Some("abc".to_owned()),
            sine: Some((1000.0, 0.1)),
            settings: None,
            report: Report {
                project: project.clone(),
                name: format!("run-{id}"),
                kind: Kind::Op,
                summary: vec!["said".to_owned()],
                notes: Vec::new(),
                warnings: Vec::new(),
                tables: Vec::new(),
                audio: Vec::new(),
                cached: false,
                seconds: 0.5,
            },
        }
    }

    #[test]
    fn what_is_kept_comes_back_and_what_is_kept_no_longer_goes() {
        let cache = tempfile::TempDir::new().unwrap();
        let project: ProjectPath = "amps/one".parse().unwrap();
        let other: ProjectPath = "amps/two".parse().unwrap();
        assert!(kept_of(cache.path(), &project).is_empty());
        for id in 1..=3 {
            let still: Vec<u64> = (1..=id).collect();
            keep(cache.path(), &project, &one(&project, id), &still);
        }
        keep(cache.path(), &other, &one(&other, 9), &[9]);
        let back = kept_of(cache.path(), &project);
        assert_eq!(
            back.iter().map(|kept| kept.id).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(back[2].report.name, "run-3");
        assert_eq!(back[2].sine, Some((1000.0, 0.1)));
        assert_eq!(back[2].stamp.as_deref(), Some("abc"));
        // Each project has its own.
        assert_eq!(kept_of(cache.path(), &other).len(), 1);
        // One pushed out is taken away with the next that is kept.
        keep(cache.path(), &project, &one(&project, 4), &[2, 3, 4]);
        assert_eq!(
            kept_of(cache.path(), &project)
                .iter()
                .map(|kept| kept.id)
                .collect::<Vec<_>>(),
            [2, 3, 4]
        );
        // A file that is no report is passed over.
        let directory = kept_dir(cache.path(), &project);
        std::fs::write(directory.join("5.json"), "not a report").unwrap();
        assert_eq!(kept_of(cache.path(), &project).len(), 3);
    }
}
