//! What ngspice is given and what it says: finding it, the deck for one
//! run, and its complaints in our words, about our parts.

use std::fmt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use daudio_core::netlist::{NameMap, Origin};

/// The ngspice this is developed and measured against (`docs/ngspice.md`).
pub const PINNED: u32 = 47;

/// The ngspice on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ngspice {
    pub program: PathBuf,
    pub version: (u32, u32),
}

/// From `** ngspice-47 : Circuit level simulation program` or
/// `ngspice-44.2`.
pub fn version_in(text: &str) -> Option<(u32, u32)> {
    let rest = text.split("ngspice-").nth(1)?;
    let digits = |text: &str| -> String { text.chars().take_while(char::is_ascii_digit).collect() };
    let major = digits(rest);
    let minor = rest[major.len()..]
        .strip_prefix('.')
        .map(digits)
        .unwrap_or_default();
    Some((major.parse().ok()?, minor.parse().unwrap_or(0)))
}

/// How often, and how far apart, a program that is busy is tried again.
pub(crate) const BUSY_TRIES: u32 = 50;
pub(crate) const BUSY_WAIT: std::time::Duration = std::time::Duration::from_millis(10);

/// Whether a program could not be started only because it is open for
/// writing somewhere ("text file busy"): one being installed, or one
/// just written while another thread of this process was starting a
/// program of its own, whose child holds every open file for the moment
/// before it becomes that program. It is there, and is tried again.
pub(crate) fn busy(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::ExecutableFileBusy
}

impl Ngspice {
    /// The one `DAUDIO_NGSPICE` names, or `ngspice` on the path.
    pub fn find() -> Result<Self, SimError> {
        let program = std::env::var_os("DAUDIO_NGSPICE")
            .map_or_else(|| PathBuf::from("ngspice"), PathBuf::from);
        Self::at(program)
    }

    /// This program, asked for its version.
    pub fn at(program: PathBuf) -> Result<Self, SimError> {
        let mut tried = 0;
        let output = loop {
            match Command::new(&program).arg("--version").output() {
                Ok(output) => break output,
                Err(error) if busy(&error) && tried < BUSY_TRIES => {
                    tried += 1;
                    std::thread::sleep(BUSY_WAIT);
                }
                Err(_) => return Err(SimError::Missing(program.display().to_string())),
            }
        };
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        match version_in(&said) {
            Some(version) => Ok(Self { program, version }),
            None => Err(SimError::Missing(program.display().to_string())),
        }
    }

    /// What to say about a version that is not the one this is measured
    /// against.
    pub fn note(&self) -> Option<String> {
        (self.version.0 != PINNED).then(|| {
            format!(
                "this is ngspice {}; dreamer-audio is measured against {PINNED}, and results \
                 may differ",
                self.version.0
            )
        })
    }
}

/// A transient run: the step results are wanted at, when it ends, from
/// when results are kept, and the longest step ngspice may take.
#[derive(Debug, Clone, PartialEq)]
pub struct Tran {
    pub step: f64,
    pub stop: f64,
    pub start: f64,
    pub max_step: Option<f64>,
}

/// A source that follows samples through a transient run: sound, of
/// which there is too much for a source to hold at once. ngspice looks
/// for the place in a piecewise-linear source from its start at every
/// step, so a source of a million points takes hours; given a few
/// hundred at a time, as the run comes to them, it takes no time at all,
/// and the run is the same run.
#[derive(Debug, Clone, PartialEq)]
pub struct Follow {
    /// The source's name in the netlist. It must be written there as a
    /// piecewise-linear one (`PWL(0 0 1 0)` will do).
    pub source: String,
    /// Samples a second.
    pub rate: f64,
    /// Its voltage at each sample, the first at the start of the run.
    /// Between two it moves in a straight line; after the last it stays.
    pub samples: std::sync::Arc<Vec<f64>>,
}

/// How many samples a followed source is given at a time: ngspice's
/// `alter` takes a thousand words, and each sample is two.
const STRETCH: usize = 400;

/// What to do with a netlist.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Analysis {
    /// Lines as SPICE writes them: `.op`, `.ac dec 20 10 100k`.
    pub lines: Vec<String>,
    /// A transient run, written here so that its step can be tightened.
    pub tran: Option<Tran>,
    /// The vectors to keep: `v(out)`, `i(v_sense_ic)`. None keeps every
    /// node's voltage and every source's current.
    pub save: Vec<String>,
    /// `reltol=1e-4`, `temp=40`.
    pub options: Vec<String>,
    /// Where the sweep ends, for saying how far a run is. A transient
    /// run's is its stop time.
    pub end: Option<f64>,
    /// A source that follows samples through the transient run.
    pub follow: Option<Follow>,
}

impl Analysis {
    /// The operating point.
    pub fn op() -> Self {
        Self {
            lines: vec![".op".to_owned()],
            ..Self::default()
        }
    }

    /// The same for the same analysis: part of what a run is kept under.
    pub fn key(&self) -> String {
        deck("", self, &[], None)
    }

    pub(crate) fn finish(&self) -> Option<f64> {
        self.tran.as_ref().map(|tran| tran.stop).or(self.end)
    }

    /// Whether the deck runs itself and writes its own results, which a
    /// run that follows samples does: it is started otherwise, and says
    /// how far it is otherwise.
    pub(crate) fn scripted(&self) -> bool {
        self.follow.is_some() && self.tran.is_some()
    }
}

/// A stretch of a followed source's samples as `alter` takes it, from two
/// samples before `from` to six after the stretch's last: the run stops
/// just past that last one, and must find the source still there.
fn stretch(follow: &Follow, from: usize) -> String {
    let first = from.saturating_sub(2);
    let last = (from + STRETCH + 6).min(follow.samples.len());
    let mut words = format!("alter @{}[pwl] = [", follow.source);
    for (n, volts) in follow.samples[first..last].iter().enumerate() {
        words.push_str(&format!(
            " {} {volts:.9e}",
            num((first + n) as f64 / follow.rate)
        ));
    }
    // A source needs two points, and a stretch of one sample has one.
    if last - first == 1 {
        words.push_str(&format!(
            " {} {:.9e}",
            num((first + 1) as f64 / follow.rate),
            follow.samples[first]
        ));
    }
    words.push_str(" ]\n");
    words
}

fn num(value: f64) -> String {
    format!("{value:e}")
}

/// Help for a run that did not converge, tried in this order: its name,
/// and the options it sets.
pub(crate) const HELP: [(&str, &[&str]); 3] = [
    (
        "stepping the supplies up",
        &["gminsteps=0", "srcsteps=200", "itl1=500"],
    ),
    ("gmin stepping", &["gminsteps=200", "itl1=500", "itl2=500"]),
    ("a tighter maximum step", &["itl4=100"]),
];

/// The whole deck for one run. `tighter` divides a transient run's
/// longest step.
pub(crate) fn deck(
    netlist: &str,
    analysis: &Analysis,
    help: &[&str],
    tighter: Option<f64>,
) -> String {
    let mut deck = netlist.to_owned();
    deck.push_str("* Analysis\n");
    let options: Vec<&str> = analysis
        .options
        .iter()
        .map(String::as_str)
        .chain(help.iter().copied())
        .collect();
    if !options.is_empty() {
        deck.push_str(&format!(".options {}\n", options.join(" ")));
    }
    if !analysis.save.is_empty() {
        deck.push_str(&format!(".save {}\n", analysis.save.join(" ")));
    }
    for line in &analysis.lines {
        deck.push_str(line);
        deck.push('\n');
    }
    if let Some(tran) = &analysis.tran {
        let longest = match (tran.max_step, tighter) {
            (longest, None) => longest,
            (longest, Some(by)) => Some(longest.unwrap_or(tran.step).min(tran.step) / by),
        };
        let mut line = format!(
            "tran {} {} {}",
            num(tran.step),
            num(tran.stop),
            num(tran.start)
        );
        if let Some(longest) = longest {
            line.push_str(&format!(" {}", num(longest)));
        }
        match &analysis.follow {
            None => deck.push_str(&format!(".{line}\n")),
            // The run as a script: it stops just before the source runs
            // out of samples, is given the next ones, and goes on. What
            // it found is written at the end, on the grid of its step.
            Some(follow) => {
                deck.push_str(".control\nset filetype=binary\noption interp\n");
                let stops = |from: usize| {
                    let at = (from + STRETCH - 1) as f64 / follow.rate;
                    (from + STRETCH < follow.samples.len() && at < tran.stop)
                        .then(|| format!("stop when time > {}\n", num(at)))
                };
                deck.push_str(&stretch(follow, 0));
                let mut stop = stops(0);
                deck.push_str(stop.as_deref().unwrap_or(""));
                deck.push_str(&format!("{line}\n"));
                let mut from = STRETCH;
                while stop.is_some() {
                    deck.push_str("delete all\n");
                    deck.push_str(&stretch(follow, from));
                    stop = stops(from);
                    deck.push_str(stop.as_deref().unwrap_or(""));
                    deck.push_str("resume\n");
                    from += STRETCH;
                }
                deck.push_str("write out.raw\n.endc\n");
            }
        }
    }
    deck.push_str(".end\n");
    deck
}

/// Something ngspice complained about, in our words and about our parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub message: String,
    /// The components and nets it is about: `C8`, `nets.mid`.
    pub at: Vec<String>,
    /// Whether help with convergence may cure it.
    pub convergence: bool,
}

/// Why a run gave no results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimError {
    /// There is no ngspice; the program that was tried.
    Missing(String),
    /// A file could not be written or read.
    Io(String),
    Cancelled,
    /// It ran longer than this.
    TimedOut(Duration),
    /// ngspice ran and complained. `log` is all it said.
    Failed {
        troubles: Vec<Trouble>,
        log: String,
    },
}

impl fmt::Display for SimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(program) => write!(
                f,
                "there is no ngspice ({program} was tried); `daudio doctor` says how to install it"
            ),
            Self::Io(error) => write!(f, "{error}"),
            Self::Cancelled => write!(f, "the run was cancelled"),
            Self::TimedOut(limit) => write!(
                f,
                "the run was stopped after {} s, its time limit",
                limit.as_secs_f64()
            ),
            Self::Failed { troubles, .. } => {
                let said: Vec<&str> = troubles.iter().map(|t| t.message.as_str()).collect();
                write!(f, "{}", said.join("\n"))
            }
        }
    }
}

impl std::error::Error for SimError {}

/// `a`, `a and b`, `a, b and c`.
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// A node as ngspice names it, in our words, and what it is about.
fn node(name: &str, map: &NameMap) -> (String, Vec<String>) {
    let name = name.trim_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace());
    if let Some(net) = map.net_of(name) {
        let on = map.on.get(net).cloned().unwrap_or_default();
        let mut at = vec![format!("nets.{net}")];
        at.extend(on.iter().cloned());
        let what = if on.is_empty() {
            format!("the net {net}")
        } else {
            format!("the net {net} (on it: {})", listed(&on))
        };
        return (what, at);
    }
    match map.origin_of(name) {
        Some(Origin::Component(reference)) => (
            format!("a node inside {reference}"),
            vec![reference.clone()],
        ),
        Some(origin) => (format!("a node of {origin}"), Vec::new()),
        None => (format!("the node {name}"), Vec::new()),
    }
}

/// What an element is part of, in our words.
fn element(name: &str, map: &NameMap) -> (String, Vec<String>) {
    match map.origin_of(name) {
        Some(Origin::Component(reference)) => (reference.clone(), vec![reference.clone()]),
        Some(origin) => (origin.to_string(), Vec::new()),
        None => (format!("the element {name}"), Vec::new()),
    }
}

/// Whether a singular matrix was got over, going by the lines after it.
/// ngspice meets one where a node has no way to anywhere at its first
/// guess (every voltage zero), and then steps towards the circuit as it
/// is: a stepping that is completed ends with that circuit solved, with
/// nothing added to it, so its answer is the circuit's. One that only a
/// transient run got past is a node with no direct current to it, whose
/// voltage is whatever it started at.
fn got_over(after: &[&str]) -> bool {
    for line in after {
        let lower = line.to_ascii_lowercase();
        if lower.contains("stepping completed") {
            return true;
        }
        if lower.contains("source stepping failed") || lower.contains("transient op") {
            return false;
        }
    }
    false
}

/// Whether ngspice met a singular matrix and got over it (see
/// [`troubles`], which then says nothing of it).
pub fn got_over_singular(log: &str) -> bool {
    let lines: Vec<&str> = log.lines().collect();
    lines.iter().enumerate().any(|(index, line)| {
        line.to_ascii_lowercase().contains("singular matrix") && got_over(&lines[index + 1..])
    })
}

/// Everything ngspice complained about in what it printed.
pub fn troubles(log: &str, map: &NameMap) -> Vec<Trouble> {
    let mut found: Vec<Trouble> = Vec::new();
    let mut general: Vec<String> = Vec::new();
    let mut add = |message: String, at: Vec<String>, convergence: bool| {
        if !found.iter().any(|trouble| trouble.message == message) {
            found.push(Trouble {
                message,
                at,
                convergence,
            });
        }
    };
    let lines: Vec<&str> = log.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        let lower = line.to_ascii_lowercase();
        if let Some(at) = lower.find("singular matrix") {
            if got_over(&lines[index + 1..]) {
                continue;
            }
            // `check node mid`, `check nodes a and b`.
            let rest = &line[at..];
            let nodes: Vec<&str> = rest
                .split_once("check node")
                .map(|(_, nodes)| nodes.trim_start_matches('s'))
                .map(|nodes| nodes.split(" and ").map(str::trim).collect())
                .unwrap_or_default();
            if nodes.is_empty() {
                add(
                    "the circuit's equations have no one solution (ngspice: singular matrix)"
                        .to_owned(),
                    Vec::new(),
                    false,
                );
            }
            for name in nodes.into_iter().filter(|name| !name.is_empty()) {
                let (what, at) = node(name, map);
                add(
                    format!(
                        "{what} has no defined voltage: no direct current can reach it from \
                         the rest of the circuit (ngspice: singular matrix)"
                    ),
                    at,
                    false,
                );
            }
        } else if let Some(at) = lower.find("can't find model '") {
            let model = line[at + 18..].split('\'').next().unwrap_or_default();
            let part = lines
                .get(index + 1)
                .and_then(|next| next.split_whitespace().next())
                .unwrap_or_default();
            let (what, at) = element(part, map);
            add(
                format!("the model {model} of {what} is not in the netlist"),
                at,
                false,
            );
        } else if let Some(at) = lower.find("unknown subckt:") {
            let mut words = line[at + 15..].split_whitespace();
            let part = words.next().unwrap_or_default();
            let model = words.last().unwrap_or_default();
            let (what, at) = element(part, map);
            add(
                format!("the subcircuit {model} of {what} is not in the netlist"),
                at,
                false,
            );
        } else if lower.contains("timestep too small") {
            let about = if let Some((_, name)) = line.split_once("trouble with node") {
                Some(node(name, map))
            } else if let Some((_, rest)) = line.split_once("trouble with ") {
                rest.split_whitespace()
                    .last()
                    .map(|instance| element(instance, map))
            } else {
                None
            };
            let (what, at) = about.unwrap_or_default();
            let time = lower
                .split_once("time = ")
                .and_then(|(_, rest)| rest.split([',', ';', ' ']).next())
                .unwrap_or_default();
            let mut message =
                "the transient run stopped: ngspice could not take a step small enough".to_owned();
            if !time.is_empty() {
                message.push_str(&format!(" at {time} s"));
            }
            if !what.is_empty() {
                message.push_str(&format!("; it had trouble with {what}"));
            }
            add(message, at, true);
        } else if [
            "dc solution failed",
            "transient op failed",
            "iteration limit reached",
            "no convergence",
        ]
        .iter()
        .any(|text| lower.contains(text))
        {
            add(
                format!(
                    "ngspice found no operating point ({})",
                    line.trim()
                        .trim_start_matches("Error: ")
                        .trim_start_matches("doAnalyses: ")
                ),
                Vec::new(),
                true,
            );
        } else if lower.contains("error on line") || lower.trim_start().starts_with("error:") {
            // What follows an error it has already explained says nothing new.
            if lower.contains("incomplete or empty netlist") || lower.contains("no simulations run")
            {
                continue;
            }
            let said = line.trim().trim_start_matches("Error: ").to_owned();
            let next = lines.get(index + 1).map_or("", |next| next.trim());
            general.push(format!("ngspice: {said} {next}").trim().to_owned());
        }
    }
    // An error ngspice only announces says nothing beside one that was
    // understood; alone, it is all there is.
    if found.is_empty() {
        general.dedup();
        found = general
            .into_iter()
            .map(|message| Trouble {
                message,
                at: Vec::new(),
                convergence: false,
            })
            .collect();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> NameMap {
        let mut map = NameMap::default();
        map.nodes.insert("mid".to_owned(), "mid".to_owned());
        map.nodes.insert("out".to_owned(), "out".to_owned());
        map.on
            .insert("mid".to_owned(), vec!["C8".to_owned(), "C9".to_owned()]);
        for (element, reference) in [("q1", "Q1"), ("x_u1a", "U1a")] {
            map.elements
                .insert(element.to_owned(), Origin::Component(reference.to_owned()));
        }
        map
    }

    #[test]
    fn versions_are_read_as_ngspice_prints_them() {
        assert_eq!(
            version_in("** ngspice-47 : Circuit level simulation program"),
            Some((47, 0))
        );
        assert_eq!(version_in("ngspice-44.2"), Some((44, 2)));
        assert_eq!(version_in("spice3f5"), None);
        let old = Ngspice {
            program: "ngspice".into(),
            version: (42, 0),
        };
        assert_eq!(
            old.note().unwrap(),
            "this is ngspice 42; dreamer-audio is measured against 47, and results may differ"
        );
    }

    #[test]
    fn a_deck_is_the_netlist_and_then_the_analysis() {
        let analysis = Analysis {
            lines: vec![".ac dec 20 10 100k".to_owned()],
            save: vec!["v(out)".to_owned(), "v(in)".to_owned()],
            options: vec!["temp=40".to_owned()],
            ..Analysis::default()
        };
        assert_eq!(
            deck("* t\nR1 a 0 1e3\n", &analysis, &[], None),
            "* t\nR1 a 0 1e3\n* Analysis\n.options temp=40\n.save v(out) v(in)\n\
             .ac dec 20 10 100k\n.end\n"
        );
        let tran = Analysis {
            tran: Some(Tran {
                step: 1e-5,
                stop: 0.05,
                start: 0.0,
                max_step: None,
            }),
            ..Analysis::default()
        };
        assert_eq!(
            deck("", &tran, HELP[2].1, Some(8.0)),
            "* Analysis\n.options itl4=100\n.tran 1e-5 5e-2 0e0 1.25e-6\n.end\n"
        );
        assert_eq!(Analysis::op().key(), "* Analysis\n.op\n.end\n");
        assert_eq!(tran.finish(), Some(0.05));
    }

    #[test]
    fn complaints_are_said_about_our_parts() {
        let said = |log: &str| -> Vec<String> {
            troubles(log, &map())
                .iter()
                .map(|trouble| format!("{} {:?}", trouble.message, trouble.at))
                .collect()
        };
        assert_eq!(
            said(
                "Warning: singular matrix:  check node mid\nNote: Starting dynamic gmin stepping\nWarning: singular matrix:  check node mid\n"
            ),
            [
                "the net mid (on it: C8 and C9) has no defined voltage: no direct current can reach \
              it from the rest of the circuit (ngspice: singular matrix) \
              [\"nets.mid\", \"C8\", \"C9\"]"
            ]
        );
        // One it got over by stepping to the circuit as it is, is no
        // complaint: these are ngspice 47's lines for a node whose only
        // way to ground conducts nothing at zero volts.
        let over = "Warning: singular matrix:  check node mid\nNote: Starting dynamic gmin stepping\nNote: Dynamic gmin stepping completed\n";
        assert_eq!(said(over), [] as [&str; 0]);
        assert!(got_over_singular(over));
        // The second way it has, after the first failed.
        let second = "Warning: singular matrix:  check node mid\nNote: Starting dynamic gmin stepping\nWarning: singular matrix:  check node mid\nWarning: Dynamic gmin stepping failed\nNote: Starting true gmin stepping\nNote: True gmin stepping completed\n";
        assert_eq!(said(second), [] as [&str; 0]);
        // Not one that only a transient run got past, whatever a later
        // analysis of the same deck got over.
        let floating = "Warning: singular matrix:  check node mid\nNote: Starting dynamic gmin stepping\nWarning: singular matrix:  check node mid\nWarning: Dynamic gmin stepping failed\nNote: Starting true gmin stepping\nWarning: singular matrix:  check node mid\nWarning: True gmin stepping failed\nNote: Starting source stepping\nWarning: source stepping failed\nNote: Transient op started\nNote: Transient op finished successfully\nNote: Starting dynamic gmin stepping\nNote: Dynamic gmin stepping completed\n";
        assert_eq!(said(floating).len(), 1);
        assert!(
            said(floating)[0].starts_with("the net mid (on it: C8 and C9) has no defined voltage")
        );
        assert!(!got_over_singular(floating));
        assert_eq!(
            said("warning, can't find model 'nope' from line\n    q1 c b 0 nope\n"),
            ["the model nope of Q1 is not in the netlist [\"Q1\"]"]
        );
        assert_eq!(
            said(
                "Error: unknown subckt: x_u1a a b c nosub\n    in line no. 6 from file deck.cir\nError: incomplete or empty netlist\n"
            ),
            ["the subcircuit nosub of U1a is not in the netlist [\"U1a\"]"]
        );
        let stopped = troubles(
            "doAnalyses: TRAN:  Timestep too small; time = 1.07e-05, timestep = 1.25e-19: trouble with node \"out\"\n",
            &map(),
        );
        assert_eq!(
            stopped[0].message,
            "the transient run stopped: ngspice could not take a step small enough at 1.07e-05 s; \
             it had trouble with the net out"
        );
        assert!(stopped[0].convergence);
        assert_eq!(
            troubles("doAnalyses: TRAN:  Timestep too small; time = 2e-3, timestep = 1e-18: trouble with d.x_u1a.dhi-instance d.x_u1a.dhi\n", &map())[0].at,
            ["U1a"]
        );
        assert_eq!(
            said(
                "Error: The operating point could not be simulated successfully.\nDC solution failed -\n"
            ),
            ["ngspice found no operating point (DC solution failed -) []"]
        );
        assert_eq!(
            said("Error: something nobody has seen before\n  and more of it\n"),
            ["ngspice: something nobody has seen before and more of it []"]
        );
        assert!(said("Note: Starting dynamic gmin stepping\nNo. of Data Rows : 1\n").is_empty());
    }
}
