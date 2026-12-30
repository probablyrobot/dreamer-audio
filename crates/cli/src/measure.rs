//! `daudio measure`: numbers about a circuit for the agent to reason
//! from, kept with the circuit's hash and the commit, held against the
//! project's targets, and laid side by side.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Args, Subcommand};
use daudio_core::ProjectPath;
use daudio_core::analysis::Amount;
use daudio_core::circuit::Setting;
use daudio_core::measure::{
    Conditions, Measurement, QUANTITIES, State, Target, Targets, Verdict, compare, table,
};
use daudio_server::client;
use daudio_server::git::Git;
use daudio_server::measure;
use daudio_server::sim::Runner;
use serde_json::json;

use crate::circuit;
use crate::projects::{Backend, backend, without_status};

type Failure = Box<dyn std::error::Error>;

/// What measuring is, for the command's help and the tools'.
pub(crate) const ABOUT: &str = "A measurement is one number about the circuit, read out of an \
    analysis: `gain` (dB at `frequency`), `low_corner`, `high_corner` and `bandwidth` (the \
    -3 dB points), `input_impedance`, `output_impedance`, `thd` (%) and `harmonic.2` to \
    `harmonic.5` (dB) for a sine of `frequency` at `level`, `output_level` (V rms), \
    `output_power` (W into the load), `clipping` (the source's peak voltage at which the \
    distortion reaches `clips_at`, 1 %), `headroom` (dB from `level` to there), `max_output` \
    and `max_power` (at clipping), `noise` and `input_noise` (V rms, 20 Hz to 20 kHz), \
    `signal_to_noise`, `supply_current`, `supply_power`, `supply.NAME`, `output_rest` and \
    `dissipation.REF` for each part at rest. The conditions are 1 kHz at the peak voltage the \
    circuit's input states (its `level`), or 100 mV where it states none, which is ours and \
    said in the answer, unless said: `frequency`, `level`, or `power` in place of `level` (the output \
    power into the load to measure the sine at: the level that gives it is found), \
    `clips_at`, `input`, `output`, `driver`, `load`, and `controls` held somewhere else than \
    the circuit has them. With the backend running, what is measured is kept in the projects \
    repository's database with the hash of the circuit and the commit it stands at, so a \
    later measurement can be held against it: the same circuit under the same conditions is \
    one entry, however often it is measured. A project's targets (targets.json) say what a \
    quantity should be: `is` with `within`, `under`, `over`.";

/// The conditions, as the command line gives them.
#[derive(Args, Clone, Default)]
pub struct Under {
    /// Where the gain and the impedances are read, and the sine's own
    /// [default: 1kHz]
    #[arg(long, value_name = "HERTZ")]
    frequency: Option<String>,
    /// The source's own peak voltage for the sine [default: 100mV]
    #[arg(long, value_name = "VOLTS", conflicts_with = "power")]
    level: Option<String>,
    /// In place of --level: the output power into the load to measure
    /// the sine at, like 1W
    #[arg(long, value_name = "WATTS")]
    power: Option<String>,
    /// The distortion that counts as clipping [default: 1%]
    #[arg(long, value_name = "PERCENT")]
    clips_at: Option<String>,
    /// The input port that is driven [default: the first]
    #[arg(long)]
    input: Option<String>,
    /// What is measured: an output port, a probe or a net [default: the
    /// first output port]
    #[arg(long)]
    output: Option<String>,
    /// What drives the input, as JSON, where other than its port says.
    #[arg(long, value_name = "JSON")]
    driver: Option<String>,
    /// What the output drives, as JSON:
    /// '{"kind": "resistive", "resistance": "8"}'
    #[arg(long, value_name = "JSON")]
    load: Option<String>,
    /// A control held somewhere else than the circuit has it: RV1=0.5 for
    /// a rotation, SW1=bright for a switch's position (SW1='"1"' for a
    /// position called 0 or 1). May be given several times.
    #[arg(long = "control", value_name = "NAME=SETTING")]
    controls: Vec<String>,
}

/// A control's setting as it is written: a number from 0 to 1 is a
/// rotation, anything else a switch's position; in quotes it is a
/// position whatever it looks like (`SW1='"1"'`).
fn setting(text: &str) -> Result<(String, Setting), Failure> {
    let Some((name, value)) = text.split_once('=') else {
        return Err(format!("`{text}` is not a control's setting: write it like RV1=0.5").into());
    };
    let value = value.trim();
    let quoted = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'));
    let setting = match (quoted, value.parse::<f64>()) {
        (Some(position), _) => Setting::Position(position.to_owned()),
        (None, Ok(turn)) if (0.0..=1.0).contains(&turn) => Setting::Rotation(turn),
        (None, _) => Setting::Position(value.to_owned()),
    };
    Ok((name.trim().to_owned(), setting))
}

impl Under {
    pub(crate) fn conditions(&self) -> Result<Conditions, Failure> {
        let termination = |name: &str, text: &Option<String>| {
            text.as_deref()
                .map(|text| {
                    serde_json::from_str(text).map_err(|error| {
                        format!(
                            "`--{name}` is JSON, like {{\"kind\": \"resistive\", \"resistance\": \
                             \"8\"}}: {error}"
                        )
                    })
                })
                .transpose()
        };
        let amount = |text: &Option<String>| text.clone().map(Amount);
        let conditions = Conditions {
            frequency: amount(&self.frequency),
            level: amount(&self.level),
            power: amount(&self.power),
            clips_at: self.clips_at.clone(),
            input: self.input.clone(),
            output: self.output.clone(),
            driver: termination("driver", &self.driver)?,
            load: termination("load", &self.load)?,
            controls: self
                .controls
                .iter()
                .map(|text| setting(text))
                .collect::<Result<_, _>>()?,
        };
        let problems = conditions.problems();
        if !problems.is_empty() {
            return Err(problems.join("\n").into());
        }
        Ok(conditions)
    }
}

#[derive(Subcommand)]
pub enum MeasureCommand {
    /// Measure the circuit: the quantities named, or every one. This is
    /// what `daudio measure` alone does.
    #[command(after_help = ABOUT)]
    Run {
        /// gain, thd, clipping, noise, dissipation.Q1, ...
        quantities: Vec<String>,
        #[command(flatten)]
        under: Under,
        /// The circuit as a commit of the projects repository has it.
        #[arg(long, value_name = "COMMIT")]
        commit: Option<String>,
    },
    /// List what can be measured.
    What,
    /// What was measured of the project before, the oldest first: every
    /// number, or the quantities named.
    History { quantities: Vec<String> },
    /// Two measurements side by side. A and B are each `now` (the
    /// circuit as it is), `#3` (an entry of the history) or a commit;
    /// without them, the circuit now under the conditions given and
    /// under those with `--against`.
    #[command(after_help = ABOUT)]
    Compare {
        a: Option<String>,
        b: Option<String>,
        #[command(flatten)]
        under: Under,
        /// For the second side, a control held somewhere else: RV1=0.8.
        /// May be given several times.
        #[arg(long, value_name = "NAME=SETTING")]
        against: Vec<String>,
        /// Only these quantities.
        #[arg(long = "only", value_name = "QUANTITY")]
        quantities: Vec<String>,
    },
    /// The project's targets.
    Targets,
    /// Set a target: what a quantity should be.
    #[command(after_help = ABOUT)]
    Target {
        /// What to call it: "gain", "thd at 1 W".
        name: String,
        /// The quantity: gain, thd, dissipation.Q1, ...
        measure: String,
        /// The value it should have, with --within: 20dB
        #[arg(long)]
        is: Option<String>,
        /// How far from that it may be: 1dB, or a part of it, 5%
        #[arg(long)]
        within: Option<String>,
        #[arg(long)]
        under: Option<String>,
        #[arg(long)]
        over: Option<String>,
        #[command(flatten)]
        conditions: Under,
    },
    /// Take a target out.
    Untarget { name: String },
    /// Measure what the targets ask for and say of each whether it is
    /// met. Ends in failure when one is not.
    Check,
}

/// What can be measured, a line each.
pub(crate) fn what() -> String {
    let mut text = String::new();
    for quantity in &QUANTITIES {
        let name = if quantity.each {
            format!("{}.NAME", quantity.name)
        } else {
            quantity.name.to_owned()
        };
        text.push_str(&format!("{name} ({}): {}\n", quantity.unit, quantity.about));
    }
    text
}

/// Measures a project's circuit: through the backend, which keeps what
/// it measured, or here, which does not. The measurement, and whether
/// it was kept.
pub(crate) async fn measured(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    conditions: &Conditions,
    quantities: &[String],
    commit: Option<&str>,
) -> Result<(Measurement, bool), Failure> {
    measure::wanted(quantities)?;
    match backend(projects).await? {
        Backend::Running(info) => {
            let mut body = json!({ "conditions": conditions, "quantities": quantities });
            if let Some(project) = chosen {
                body["project"] = json!(project);
            }
            if let Some(commit) = commit {
                body["commit"] = json!(commit);
            }
            let answer =
                client::post_within(&info, "/api/measure", &body, Duration::from_secs(3 * 3600))
                    .await
                    .map_err(without_status)?;
            Ok((serde_json::from_value(answer)?, true))
        }
        Backend::None(store) => {
            let Some(project) = chosen else {
                return Err(
                    "no backend is running to say which project is selected; name one with \
                     --project"
                        .into(),
                );
            };
            store.must_be_project(project)?;
            let repository = store.repository();
            let git = Git::new();
            let (circuit, revision, changed) = match commit {
                Some(commit) => {
                    let (hash, circuit) = measure::circuit_at(&git, repository, project, commit)?;
                    (circuit, hash, false)
                }
                None => {
                    let (_, _, circuit) = circuit::on_disk(projects, Some(project)).await?;
                    let (revision, changed) = measure::revision(&git, repository, project);
                    (circuit, revision, changed)
                }
            };
            let runner = Runner::new(repository.cache_dir().join("sim"), |_| {});
            let library = daudio_server::models::library_of(repository)?;
            let found = measure::measure(
                &runner,
                &library,
                &circuit,
                &store.directory(project),
                project,
                conditions,
                quantities,
            )
            .await?;
            Ok((
                Measurement {
                    project: project.clone(),
                    serial: None,
                    circuit: measure::circuit_hash(&circuit, &library)?,
                    revision,
                    changed,
                    day: String::new(),
                    conditions: conditions.clone(),
                    values: found.values,
                    missing: found.missing,
                },
                false,
            ))
        }
    }
}

const NOT_KEPT: &str = "not kept: the backend is not running, and it is the one that writes \
    the history; start it with `daudio up` or `daudio serve`\n";

/// A measurement as text, saying so when it was not kept.
pub(crate) fn measured_text(measurement: &Measurement, kept: bool) -> String {
    let mut text = format!("{}: {}", measurement.project, measurement.text());
    if !kept {
        text.push_str(NOT_KEPT);
    }
    text
}

/// The history of a project, read from the repository's database.
pub(crate) async fn history(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, Vec<Measurement>), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let all = measure::history_of(store.repository(), &project)?;
    Ok((project, all))
}

/// A history as text: every number of each entry, or a line an entry
/// with the quantities named.
pub(crate) fn history_text(
    project: &ProjectPath,
    all: &[Measurement],
    quantities: &[String],
) -> String {
    if all.is_empty() {
        return format!(
            "{project}: nothing has been measured and kept yet: `daudio measure` with the \
             backend running\n"
        );
    }
    let mut text = format!("{project}:\n");
    for measurement in all {
        if quantities.is_empty() {
            text.push_str(&measurement.text());
            continue;
        }
        let named: Vec<String> = quantities
            .iter()
            .flat_map(|name| {
                measurement.values.iter().filter(move |value| {
                    value.quantity == *name
                        || (!name.contains('.') && value.quantity.split('.').next() == Some(name))
                })
            })
            .map(|value| format!("  {}\n", value.line()))
            .collect();
        // An entry that has none of them is left out.
        if !named.is_empty() {
            text.push_str(&format!("{}\n", measurement.heading()));
            text.extend(named);
        }
    }
    text
}

/// One side of a comparison: `now`, `#3`, or a commit.
async fn side(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    which: &str,
    conditions: &Conditions,
    quantities: &[String],
) -> Result<Measurement, Failure> {
    if which == "now" {
        return Ok(measured(projects, chosen, conditions, quantities, None)
            .await?
            .0);
    }
    if let Some(serial) = which.strip_prefix('#') {
        let serial: u32 = serial
            .parse()
            .map_err(|_| format!("`{which}` is not an entry of the history: write it like #3"))?;
        let (project, all) = history(projects, chosen).await?;
        return all
            .into_iter()
            .find(|measurement| measurement.serial == Some(serial))
            .ok_or_else(|| {
                format!("{project} has no entry #{serial}: `daudio measure history` lists them")
                    .into()
            });
    }
    Ok(
        measured(projects, chosen, conditions, quantities, Some(which))
            .await?
            .0,
    )
}

/// Two measurements side by side, as a table.
pub(crate) async fn compared(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    sides: (Option<&str>, Option<&str>),
    conditions: &Conditions,
    against: &[(String, Setting)],
    quantities: &[String],
) -> Result<String, Failure> {
    let (a, b) = match sides {
        (None, None) => {
            if against.is_empty() {
                return Err(
                    "say what to compare: two of `now`, `#N` and a commit, or `--against \
                     RV1=0.8` for the circuit now with a control held somewhere else"
                        .into(),
                );
            }
            let mut other = conditions.clone();
            other.controls.extend(against.iter().cloned());
            (
                measured(projects, chosen, conditions, quantities, None)
                    .await?
                    .0,
                measured(projects, chosen, &other, quantities, None)
                    .await?
                    .0,
            )
        }
        (Some(a), b) => {
            if !against.is_empty() {
                return Err(
                    "`--against` compares the circuit now under two settings: leave out A and B"
                        .into(),
                );
            }
            (
                side(projects, chosen, a, conditions, quantities).await?,
                side(projects, chosen, b.unwrap_or("now"), conditions, quantities).await?,
            )
        }
        (None, Some(_)) => unreachable!("the second is only given after the first"),
    };
    let mut rows = compare(&a, &b);
    if !quantities.is_empty() {
        rows.retain(|row| {
            quantities.iter().any(|name| {
                row.quantity == *name
                    || (!name.contains('.') && row.quantity.split('.').next() == Some(name))
            })
        });
    }
    let mut text = format!("{}:\n", a.project);
    text.push_str(&table(&a.heading(), &b.heading(), &rows));
    if a.circuit == b.circuit && a.conditions.key() == b.conditions.key() {
        text.push_str("both are the same circuit under the same conditions\n");
    }
    Ok(text)
}

/// The directory of a project, to read and write its targets in.
async fn directory(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, PathBuf), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let directory = store.directory(&project);
    Ok((project, directory))
}

pub(crate) async fn targets(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, Targets), Failure> {
    let (project, directory) = directory(projects, chosen).await?;
    Ok((project, measure::targets(&directory)?))
}

pub(crate) fn targets_text(project: &ProjectPath, targets: &Targets) -> String {
    if targets.targets.is_empty() {
        return format!(
            "{project}: no targets yet: `daudio measure target gain gain --is 20dB --within 1dB`\n"
        );
    }
    let mut text = format!("{project}:\n");
    for target in &targets.targets {
        text.push_str(&format!("  {}: {}", target.name, target.wanted()));
        if target.conditions != Conditions::default() {
            text.push_str(&format!(", {}", target.conditions.said()));
        }
        text.push('\n');
    }
    text
}

/// Sets a target, in place of the one of its name.
pub(crate) async fn set_target(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    target: Target,
) -> Result<String, Failure> {
    let (project, directory) = directory(projects, chosen).await?;
    let said = format!("{project}: {} is {}\n", target.name, target.wanted());
    let targets = measure::targets(&directory)?.with(target)?;
    measure::write_targets(&directory, &targets)?;
    Ok(said)
}

pub(crate) async fn remove_target(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    name: &str,
) -> Result<String, Failure> {
    let (project, directory) = directory(projects, chosen).await?;
    let targets = measure::targets(&directory)?.without(name)?;
    measure::write_targets(&directory, &targets)?;
    Ok(format!("{project}: {name} is no longer a target\n"))
}

/// Measures what the targets ask for, and holds each against it.
pub(crate) async fn checked(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, Vec<Verdict>, bool), Failure> {
    let (project, targets) = targets(projects, chosen).await?;
    let mut all = Vec::new();
    let mut kept = true;
    for (conditions, quantities) in targets.plan() {
        // The whole kind where one of several is wanted: `dissipation`
        // for `dissipation.Q1`.
        let (measurement, was_kept) =
            measured(projects, Some(&project), &conditions, &quantities, None).await?;
        kept &= was_kept;
        all.push(measurement);
    }
    Ok((project, measure::verdicts(&targets, &all), kept))
}

pub(crate) fn checked_text(project: &ProjectPath, verdicts: &[Verdict], kept: bool) -> String {
    if verdicts.is_empty() {
        return format!(
            "{project}: no targets to check: `daudio measure target gain gain --is 20dB \
             --within 1dB`\n"
        );
    }
    let mut text = format!("{project}:\n");
    for verdict in verdicts {
        text.push_str(&format!("  {}\n", verdict.text));
    }
    let count = |state: State| {
        verdicts
            .iter()
            .filter(|verdict| verdict.state == state)
            .count()
    };
    text.push_str(&format!("{} of {} met", count(State::Pass), verdicts.len()));
    if count(State::Unknown) > 0 {
        text.push_str(&format!(", {} not measured", count(State::Unknown)));
    }
    text.push('\n');
    if !kept {
        text.push_str(NOT_KEPT);
    }
    text
}

/// A target from what a command or a tool was given.
pub(crate) fn target(
    name: &str,
    measure: &str,
    bounds: [Option<&str>; 4],
    conditions: Conditions,
) -> Target {
    let [is, within, under, over] = bounds.map(|text| text.map(str::to_owned));
    Target {
        name: name.to_owned(),
        measure: measure.to_owned(),
        is,
        within,
        under,
        over,
        conditions,
    }
}

pub async fn run(
    command: Option<MeasureCommand>,
    project: Option<ProjectPath>,
    projects: std::io::Result<PathBuf>,
    as_json: bool,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    let chosen = project.as_ref();
    match command.unwrap_or(MeasureCommand::Run {
        quantities: Vec::new(),
        under: Under::default(),
        commit: None,
    }) {
        MeasureCommand::Run {
            quantities,
            under,
            commit,
        } => {
            let (measurement, kept) = measured(
                &projects,
                chosen,
                &under.conditions()?,
                &quantities,
                commit.as_deref(),
            )
            .await?;
            if as_json {
                println!("{:#}", json!({ "measurement": measurement, "kept": kept }));
            } else {
                print!("{}", measured_text(&measurement, kept));
            }
        }
        MeasureCommand::What => print!("{}", what()),
        MeasureCommand::History { quantities } => {
            measure::wanted(&quantities)?;
            let (project, all) = history(&projects, chosen).await?;
            if as_json {
                println!("{:#}", json!({ "project": project, "measurements": all }));
            } else {
                print!("{}", history_text(&project, &all, &quantities));
            }
        }
        MeasureCommand::Compare {
            a,
            b,
            under,
            against,
            quantities,
        } => {
            let against: Vec<(String, Setting)> = against
                .iter()
                .map(|text| setting(text))
                .collect::<Result<_, _>>()?;
            print!(
                "{}",
                compared(
                    &projects,
                    chosen,
                    (a.as_deref(), b.as_deref()),
                    &under.conditions()?,
                    &against,
                    &quantities,
                )
                .await?
            );
        }
        MeasureCommand::Targets => {
            let (project, targets) = targets(&projects, chosen).await?;
            if as_json {
                println!(
                    "{:#}",
                    json!({ "project": project, "targets": targets.targets })
                );
            } else {
                print!("{}", targets_text(&project, &targets));
            }
        }
        MeasureCommand::Target {
            name,
            measure,
            is,
            within,
            under,
            over,
            conditions,
        } => {
            let target = target(
                &name,
                &measure,
                [
                    is.as_deref(),
                    within.as_deref(),
                    under.as_deref(),
                    over.as_deref(),
                ],
                conditions.conditions()?,
            );
            print!("{}", set_target(&projects, chosen, target).await?);
        }
        MeasureCommand::Untarget { name } => {
            print!("{}", remove_target(&projects, chosen, &name).await?);
        }
        MeasureCommand::Check => {
            let (project, verdicts, kept) = checked(&projects, chosen).await?;
            if as_json {
                println!("{:#}", json!({ "project": project, "verdicts": verdicts }));
            } else {
                print!("{}", checked_text(&project, &verdicts, kept));
            }
            if verdicts.iter().any(|verdict| verdict.state == State::Fail) {
                return Ok(ExitCode::from(1));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
