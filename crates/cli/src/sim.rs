//! `daudio sim`: what the simulator is given, the analyses a project
//! keeps, and running them.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::Subcommand;
use daudio_core::ProjectPath;
use daudio_core::analysis::{Analyses, Analysis};
use daudio_core::netlist::{Netlist, Options, netlist};
use daudio_server::client;
use daudio_server::sim::{Report, Runner, analyses};
use serde_json::json;

use crate::circuit;
use crate::projects::{Backend, backend, without_status};

type Failure = Box<dyn std::error::Error>;

/// How an analysis is written, for the command's help and the tool's.
pub(crate) const SETTINGS: &str = "An analysis is a JSON object with a `name` and a `kind`, and \
    only the settings that differ from the kind's usual ones. Kinds: `op` (operating point: every \
    voltage, current and dissipation, with a warning for a transistor saturated or cut off and \
    an op-amp output at a rail, by rules that are ours and said; other devices are named as \
    not judged), `ac` (gain and phase from `reference` to `output`, and the \
    input and output impedance, from `start` to `stop` with `points` in a decade), `tran` (a \
    `signal` at the input for `time`, sampled at `rate`: 96 kHz, or forty times a sine's \
    frequency where that is more; with no `signal` on a circuit that has no input, an \
    oscillator for one, what it does once its supplies are switched on), `dc` (the direct voltage of `source`, \
    an input or supply port, swept from `start` to `stop` in `points`), `transfer` (the output \
    against the input over one cycle of a sine `signal`: where a stage clips), `noise` (at the \
    output and referred to the input, from `start` to `stop`), `dissipation` (what each part dissipates on average with a sine \
    `signal` at the input, at each of `levels` shares of its amplitude, 1, 0.8, 0.64, 0.5 and \
    0.35 if not said: where an output stage is warmest; there is no usual one), `render` (a clip `signal` \
    through the circuit, written as sound: simulated at `oversample` times `rate` (4 times \
    48 kHz), for `time` or the clip's length; `output_full_scale` is the voltage a full-scale \
    sample of what is written stands for, the clip's own if not said; `cabinet`, a WAV in the \
    project's audio/, is an impulse response applied after the simulation). Any kind: `input` (the port \
    driven), `output` (an output port, a probe or a net; the first output port if not said; a `load` \
    goes on the port or the net that is named), \
    `controls` to hold for this analysis ({\"RV1\": 0.8, \"SW1\": \"2\"}), `sweep` to run it at \
    several settings of one control ({\"control\": \"RV1\", \"steps\": 5} or {\"control\": \
    \"SW1\"} or with `values`; a `tran` with a sine can sweep the signal too, {\"control\": \
    \"amplitude\", \"values\": [\"10m\", \"100m\", \"1\"]} or \"frequency\", for distortion \
    against level or frequency), `reltol` (1e-5 or less for distortion far below a percent), `temperature` (degrees \
    Celsius; 27 if not said, and only the semiconductors are moved), \
    `limit` (seconds a run may take), `driver` and `load` to put another source or load on \
    the ports for this analysis ({\"kind\": \"pickup\", \"resistance\": \"8k\", \
    \"inductance\": \"3\", \"capacitance\": \"500p\"} or \"line\" or \"ideal\"; {\"kind\": \
    \"resistive\" or \"speaker\", \"resistance\": \"8\"}), `volume` for a guitar's volume \
    control after a pickup ({\"pot\": \"500k\", \"at\": 0.5}, `at` being the part of the \
    resistance under the wiper). Signals: {\"kind\": \"sine\", \"frequency\", \
    \"amplitude\"}, {\"kind\": \"two_tone\", \"frequencies\": [f1, f2], \"amplitude\"}, \
    {\"kind\": \"step\", \"from\", \"to\"}, {\"kind\": \"burst\", \"frequency\", \"amplitude\", \
    \"cycles\"}, {\"kind\": \"clip\", \"file\" (a WAV in the project's audio/), \"full_scale\"}, \
    {\"kind\": \"sound\", \"name\" (a sound of the library, `daudio sounds`; its record gives \
    the level and the source to model, unless \"full_scale\" and `driver` say others)}, \
    and the signal generator, {\"kind\": \"generator\", \"wave\", \"level\", ...}, for a `tran` \
    or a `render`: waves sine, square, triangle, sawtooth, pulse, white, pink, multitone, \
    smpte and ccif (intermodulation), sweep (the response and the distortion against \
    frequency from one run), burst, impulse, step, pluck and strum (a string and a chord, to \
    listen without a clip); its `level` is a peak (\"100mV\"), a root mean square \
    (\"1Vrms\", \"-10dBV\", \"+4dBu\") or against full scale (\"-6dBFS\"). `daudio sim \
    generator` lists every wave with its settings, and the presets. \
    Quantities are written as on a schematic: \"1kHz\", \"100mV\", \"20ms\"; amplitudes are peak.";

#[derive(Subcommand)]
pub enum SimCommand {
    /// Print the SPICE netlist of the circuit: its models, supplies,
    /// source, load and components, with no analysis. The same circuit
    /// gives the same text. Exits 1, saying why, if the circuit cannot be
    /// simulated.
    Netlist {
        /// Print only the netlist's hash, the name its runs are kept under.
        #[arg(long)]
        hash: bool,
    },
    /// List the project's analyses: those in its analysis.json, and the
    /// usual one of each kind (op, ac, tran, dc, transfer, noise), which
    /// are there without being written down; a `render` needs a sound to
    /// play, so there is none until one is kept. Also the controls an
    /// analysis can hold or sweep.
    List,
    /// Keep an analysis in the project's analysis.json, replacing the one
    /// of its name.
    #[command(after_help = SETTINGS)]
    Set {
        /// The analysis as JSON: '{"name": "response", "kind": "ac", "stop": "1MHz"}'
        #[arg(required_unless_present = "file", conflicts_with = "file")]
        settings: Option<String>,
        /// Read the JSON from a file.
        #[arg(long, value_name = "FILE")]
        file: Option<PathBuf>,
    },
    /// Take an analysis out of the project's analysis.json.
    Remove { name: String },
    /// Run an analysis on the circuit and print what it found. Exits 1,
    /// saying why, if it cannot be run. The same run of the same circuit
    /// is kept and not made twice.
    #[command(after_help = SETTINGS)]
    Run {
        /// One of the project's analyses (see `daudio sim list`).
        #[arg(required_unless_present = "settings", conflicts_with = "settings")]
        name: Option<String>,
        /// Run settings given here as JSON, without keeping them.
        #[arg(long, value_name = "JSON")]
        settings: Option<String>,
        /// Run it at this temperature, in degrees Celsius, in place of
        /// the analysis's own (27 if it says none). Given more than
        /// once, it is run at each in turn: `--temp 0 --temp 50` is a
        /// cold and a hot corner.
        #[arg(long, value_name = "DEGREES", allow_hyphen_values = true)]
        temp: Vec<f64>,
        /// Also print the numbers: up to this many rows of each table.
        #[arg(long, value_name = "N")]
        rows: Option<usize>,
        /// Also write every table in full as a CSV file in this directory.
        #[arg(long, value_name = "DIR")]
        csv: Option<PathBuf>,
    },
    /// What the signal generator can make: every waveform with its
    /// settings, how a level and a note are written, and the presets.
    /// With a signal, what that one makes: its peak and its root mean
    /// square over a stretch of it. Nothing is run.
    Generator {
        /// A signal as JSON: '{"kind": "generator", "wave": "sine", "level": "-10dBV"}'
        signal: Option<String>,
    },
    /// Stop the project's runs that are going or waiting in the backend:
    /// a long render, a sweep. Says how many it stopped. Needs the
    /// backend running; a run made without one is stopped with Ctrl-C.
    Cancel,
}

/// The netlist of a project's circuit, or what keeps it from being
/// simulated, a line for each.
pub(crate) async fn netlist_of(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, Result<Netlist, Vec<String>>), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let library = daudio_server::models::library_of(store.repository())?;
    let made = netlist(&circuit, &library, Options::default())
        .map_err(|problems| problems.iter().map(ToString::to_string).collect());
    Ok((project, made))
}

/// What the generator makes at a signal's settings, or what is wrong
/// with them.
pub(crate) fn generated(signal: &str) -> Result<daudio_server::generator::Picture, Failure> {
    let settings = crate::audio::generator_of(signal)?;
    daudio_server::generator::picture(&settings).map_err(|problems| problems.join("\n").into())
}

/// An analysis from the JSON someone wrote, or what is wrong with it.
pub(crate) fn parsed(settings: &str) -> Result<Analysis, Failure> {
    let analysis: Analysis = serde_json::from_str(settings)
        .map_err(|error| format!("that is not an analysis: {error}"))?;
    let problems = analysis.problems();
    if problems.is_empty() {
        Ok(analysis)
    } else {
        Err(problems.join("\n").into())
    }
}

/// A project's analyses and its controls, as lines to read.
pub(crate) async fn listed(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, Analyses, String), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let kept = analyses::settings(&store.directory(&project))?;
    let mut text = String::new();
    for analysis in kept.all() {
        let usual = !kept.analyses.iter().any(|own| own.name == analysis.name);
        text.push_str(&format!(
            "{}: {}{}\n",
            analysis.name,
            analysis.brief(),
            if usual { " (usual settings)" } else { "" }
        ));
    }
    let controls = analyses::controls(&circuit);
    if !controls.is_empty() {
        let said: Vec<String> = controls
            .iter()
            .map(|(control, how)| format!("{control} ({how})"))
            .collect();
        text.push_str(&format!("controls to hold or sweep: {}\n", said.join(", ")));
    }
    Ok((project, kept, text))
}

/// Keeps an analysis in a project. Answers with the project and what
/// happened.
pub(crate) async fn set(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    analysis: Analysis,
) -> Result<(ProjectPath, String), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let directory = store.directory(&project);
    let mut kept = analyses::settings(&directory)?;
    let (name, brief) = (analysis.name.clone(), analysis.brief());
    let said = if kept.set(analysis) {
        analyses::write_settings(&directory, &kept)?;
        format!("kept the analysis `{name}`: {brief}")
    } else {
        format!("the analysis `{name}` is already kept as that: {brief}")
    };
    Ok((project, said))
}

/// Takes an analysis out of a project.
pub(crate) async fn remove(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    name: &str,
) -> Result<(ProjectPath, String), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let directory = store.directory(&project);
    let mut kept = analyses::settings(&directory)?;
    if !kept.remove(name) {
        let own: Vec<&str> = kept.analyses.iter().map(|a| a.name.as_str()).collect();
        return Err(format!(
            "`{project}` keeps no analysis `{name}` (it keeps: {})",
            if own.is_empty() {
                "none".to_owned()
            } else {
                own.join(", ")
            }
        )
        .into());
    }
    analyses::write_settings(&directory, &kept)?;
    Ok((project, format!("took out the analysis `{name}`")))
}

/// What to run: one of the project's analyses, or settings as given.
pub(crate) enum Which {
    Named(String),
    Settings(Box<Analysis>),
}

/// Runs an analysis: in the running backend, so that the window follows,
/// or here when there is none.
pub(crate) async fn analysed(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    which: Which,
) -> Result<Report, Failure> {
    analysed_at(projects, chosen, which, None).await
}

/// The same at a temperature, in degrees Celsius, in place of the
/// analysis's own.
pub(crate) async fn analysed_at(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    which: Which,
    temperature: Option<f64>,
) -> Result<Report, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let mut body = json!({});
            if let Some(degrees) = temperature {
                body["temperature"] = json!(degrees);
            }
            if let Some(project) = chosen {
                body["project"] = json!(project);
            }
            match which {
                Which::Named(name) => body["name"] = json!(name),
                Which::Settings(settings) => body["settings"] = json!(settings),
            }
            let answer =
                client::post_within(&info, "/api/sim/run", &body, Duration::from_secs(3 * 3600))
                    .await
                    .map_err(without_status)?;
            Ok(serde_json::from_value(answer)?)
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
            let directory = store.directory(project);
            let mut analysis = match which {
                Which::Named(name) => analyses::named(&directory, &name)?,
                Which::Settings(settings) => *settings,
            };
            if temperature.is_some() {
                analysis.temperature = temperature;
            }
            let runner = Runner::new(store.repository().cache_dir().join("sim"), |_| {});
            let library = daudio_server::models::library_of(store.repository())?;
            let sounds = daudio_server::sounds::library_of(store.repository())?;
            Ok(analyses::run(&runner, &library, &sounds, &directory, project, &analysis).await?)
        }
    }
}

/// Stops a project's runs in the running backend; how many it stopped.
pub(crate) async fn cancelled(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, u64), Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let mut body = json!({});
            if let Some(project) = chosen {
                body["project"] = json!(project);
            }
            let answer = client::post(&info, "/api/sim/cancel", &body)
                .await
                .map_err(without_status)?;
            Ok((
                serde_json::from_value(answer["project"].clone())?,
                answer["cancelled"].as_u64().unwrap_or(0),
            ))
        }
        Backend::None(_) => Err(
            "no backend is running, so no run of its is going: a run made from the command \
             line is stopped with Ctrl-C"
                .into(),
        ),
    }
}

/// `stopped 1 run` or `no run was going`.
pub(crate) fn cancelled_text(count: u64) -> String {
    match count {
        0 => "no run was going".to_owned(),
        1 => "stopped 1 run".to_owned(),
        more => format!("stopped {more} runs"),
    }
}

/// A report as text: what it found, and up to `rows` rows of each table.
pub(crate) fn report_text(report: &Report, rows: Option<usize>) -> String {
    let mut text = report.text();
    if let Some(rows) = rows {
        for table in &report.tables {
            text.push('\n');
            text.push_str(&table.text(rows));
        }
    } else if !report.tables.is_empty() {
        let names: Vec<&str> = report.tables.iter().map(|t| t.name.as_str()).collect();
        text.push_str(&format!("tables: {}\n", names.join(", ")));
    }
    text
}

fn answer(target: &circuit::Target, project: &ProjectPath, said: &str) {
    if target.json() {
        println!("{:#}", json!({ "project": project, "result": said }));
    } else {
        println!("{project}: {said}");
    }
}

pub async fn run(
    command: SimCommand,
    target: circuit::Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    match command {
        SimCommand::Netlist { hash } => {
            let (project, made) = netlist_of(&projects, target.project()).await?;
            match made {
                Ok(made) if target.json() => println!(
                    "{:#}",
                    json!({ "project": project, "hash": made.hash(), "netlist": made.text })
                ),
                Ok(made) if hash => println!("{}", made.hash()),
                Ok(made) => print!("{}", made.text),
                Err(problems) => {
                    if target.json() {
                        println!("{:#}", json!({ "project": project, "problems": problems }));
                    } else {
                        eprintln!("{project} cannot be simulated:");
                        for problem in &problems {
                            eprintln!("  {problem}");
                        }
                    }
                    return Ok(ExitCode::FAILURE);
                }
            }
        }
        SimCommand::List => {
            let (project, kept, text) = listed(&projects, target.project()).await?;
            if target.json() {
                println!(
                    "{:#}",
                    json!({ "project": project, "analyses": kept.all(), "kept": kept.analyses })
                );
            } else {
                print!("{project}:\n{text}");
            }
        }
        SimCommand::Set { settings, file } => {
            let settings = match (settings, file) {
                (Some(settings), _) => settings,
                (None, Some(file)) => std::fs::read_to_string(&file)
                    .map_err(|error| format!("{}: {error}", file.display()))?,
                (None, None) => return Err("give the analysis as JSON".into()),
            };
            let (project, said) = set(&projects, target.project(), parsed(&settings)?).await?;
            answer(&target, &project, &said);
        }
        SimCommand::Generator { signal } => match signal {
            None => {
                if target.json() {
                    println!("{:#}", daudio_server::generator::listing());
                } else {
                    print!("{}", daudio_core::generator::about());
                }
            }
            Some(signal) => {
                let picture = generated(&signal)?;
                if target.json() {
                    println!("{:#}", json!(picture));
                } else {
                    println!("{}", picture.text);
                }
            }
        },
        SimCommand::Cancel => {
            let (project, count) = cancelled(&projects, target.project()).await?;
            if target.json() {
                println!("{:#}", json!({ "project": project, "cancelled": count }));
            } else {
                println!("{project}: {}", cancelled_text(count));
            }
        }
        SimCommand::Remove { name } => {
            let (project, said) = remove(&projects, target.project(), &name).await?;
            answer(&target, &project, &said);
        }
        SimCommand::Run {
            name,
            settings,
            temp,
            rows,
            csv,
        } => {
            let settings = settings.as_deref().map(parsed).transpose()?;
            if settings.is_none() && name.is_none() {
                return Err("name an analysis, or give --settings".into());
            }
            // Once as it is, or once at each temperature asked for.
            let several = temp.len() > 1;
            let at: Vec<Option<f64>> = if temp.is_empty() {
                vec![None]
            } else {
                temp.into_iter().map(Some).collect()
            };
            let mut reports = Vec::new();
            for degrees in at {
                let which = match (&settings, &name) {
                    (Some(settings), _) => Which::Settings(Box::new(settings.clone())),
                    (None, Some(name)) => Which::Named(name.clone()),
                    (None, None) => unreachable!("one of them is given"),
                };
                let report = analysed_at(&projects, target.project(), which, degrees).await?;
                let mut wrote = None;
                if let Some(directory) = &csv {
                    std::fs::create_dir_all(directory)
                        .map_err(|error| format!("{}: {error}", directory.display()))?;
                    // The tables of each temperature under its name.
                    let before = match degrees {
                        Some(degrees) if several => format!("{degrees}C-"),
                        _ => String::new(),
                    };
                    for table in &report.tables {
                        let file = directory.join(format!(
                            "{before}{}.csv",
                            table.name.replace(['/', ' '], "-")
                        ));
                        std::fs::write(&file, table.csv())
                            .map_err(|error| format!("{}: {error}", file.display()))?;
                    }
                    wrote = Some(report.tables.len());
                }
                if !target.json() {
                    if let (true, Some(degrees)) = (several, degrees) {
                        println!("at {degrees} °C:");
                    }
                    print!("{}", report_text(&report, rows));
                    if let (Some(count), Some(directory)) = (wrote, &csv) {
                        println!("wrote {count} tables to {}", directory.display());
                    }
                }
                reports.push(report);
            }
            if target.json() {
                if several {
                    println!("{:#}", json!(reports));
                } else {
                    println!("{:#}", json!(reports[0]));
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
