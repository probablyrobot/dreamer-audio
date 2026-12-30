//! `daudio heat`: what each part of a project's circuit dissipates, how
//! warm it gets and the heatsink it needs; and the little a project
//! keeps for that.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use daudio_core::ProjectPath;
use daudio_core::analysis::Signal;
use daudio_core::heat::{Heat, HeatOp, Sink};
use daudio_core::thermal::Thermal;
use daudio_server::heat;
use daudio_server::parts;
use serde_json::json;

use crate::circuit;
use crate::sim::{self, Which};

type Failure = Box<dyn std::error::Error>;

/// What heat is and how it is read, for the command's help and the
/// tools'.
pub(crate) const ABOUT: &str = "Heat is what each part dissipates, how warm that makes it, and \
    the heatsink it needs. The watts come from runs, never from a figure typed in: the circuit \
    at rest, and, once a signal is said (a sine at the level that is full power), the average \
    over whole cycles of it at several shares of that level, the worst kept, since a class AB \
    output stage is warmest well under full power. The temperatures come from the chosen \
    parts' records in the catalogue: `tj_max` (the hottest the junction may be, in °C), \
    `rth_jc` and `rth_ja` (kelvin a watt from the junction to the case, and to the air with no \
    heatsink), and for a part with only a `power` rating that rating, less in warm air where \
    the record says `derate_above` and `temp_max`. A device in free air is at the air's \
    temperature plus its power times `rth_ja`; one on a heatsink at the sink's temperature \
    (the air's plus the sink's K/W times all the power put into it) plus its own power times \
    the washer's K/W and its `rth_jc`. Each device is `fine`, `warm` (within 25 K of its \
    junction's limit, or with less than twice its power in hand), `over`, or `unknown`: what \
    no record states is said to be unchecked and never guessed. A heatsink is told the most \
    K/W it may have for every junction on it to stay 25 K under its limit, and the catalogue's \
    heatsinks that would do. It is a chain of resistances, good to some 10 K, and is said \
    with what it rests on. What a project keeps (heat.json): the air's temperature (25 °C if \
    not said), the signal, the heatsinks with the devices on each, and the devices fixed to a \
    wall. With a board or an enclosure in the project the answer goes on to where the heat \
    ends up, as a network of thermal resistances: a part's heat goes into the air about it \
    and the copper of its nets within 10 mm, into its heatsink (in the air inside the box, or \
    the room's when it is `outside`), or into the wall it is fixed to; the air inside gives \
    the walls 5 W/m²K, the heat crosses the wall by the material's `thermal_conductivity`, \
    and the outside loses 5 W/m²K to still air and radiates by the emissivity the material's \
    record states for the finish; vents carry air through. It says the air inside, the \
    outside against what can be touched (55 °C for metal, 70 °C for what does not conduct), \
    how long the box takes to reach nine tenths of its rise, and each part's temperature \
    there. A tube through a panel stands outside, a fifth of its heat reaching the chassis. \
    Give the devices their parts with `daudio circuit set REF part ID`.";

#[derive(Args)]
pub struct Target {
    /// The project [default: the selected one]
    #[arg(long, global = true, value_name = "PATH")]
    project: Option<ProjectPath>,
    /// Print the answer as JSON.
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
pub enum HeatCommand {
    /// Print the heat of the parts. This is what `daudio heat` alone
    /// does.
    #[command(after_help = ABOUT)]
    Show {
        /// Look at the circuit at rest only, whatever signal is kept.
        #[arg(long)]
        at_rest: bool,
        /// A change to try without keeping it, as `heat_edit` takes
        /// them: '{"op": "sink", "name": "main", "devices": ["Q28"],
        /// "rth": 1.2}'. May be given more than once.
        #[arg(long = "try", value_name = "JSON")]
        tries: Vec<String>,
    },
    /// The air's temperature about the parts, in degrees Celsius; with
    /// none, the usual 25.
    Ambient {
        #[arg(value_name = "CELSIUS", allow_negative_numbers = true)]
        celsius: Option<f64>,
    },
    /// The sine dissipation is also found under: its amplitude is the
    /// input's peak voltage at full power. With --none, at rest only.
    Signal {
        /// The input's peak voltage at full power: 1.2
        #[arg(value_name = "AMPLITUDE", required_unless_present = "none")]
        amplitude: Option<String>,
        #[arg(long, default_value = "1kHz")]
        frequency: String,
        /// Shares of the amplitude to try [default: 1,0.8,0.64,0.5,0.35]
        #[arg(long, value_delimiter = ',', value_name = "SHARE,...")]
        levels: Option<Vec<f64>>,
        /// Look at rest only from now on.
        #[arg(long, conflicts_with_all = ["amplitude", "levels"])]
        none: bool,
    },
    /// Put devices on a heatsink, new or in place of the one of that
    /// name. A device comes off any other it was on.
    Sink {
        /// A name for it: main, drivers.
        name: String,
        #[arg(required = true, value_name = "REF")]
        devices: Vec<String>,
        /// The catalogue's heatsink it is: HS-1.5
        #[arg(long, value_name = "ID", conflicts_with = "rth")]
        part: Option<String>,
        /// Or its thermal resistance to the air, in kelvin a watt.
        #[arg(long, value_name = "K/W")]
        rth: Option<f64>,
        /// From each case to it, in kelvin a watt [default: 0.5, a
        /// washer with compound]
        #[arg(long, value_name = "K/W")]
        interface: Option<f64>,
        /// It stands outside the enclosure, in the room's air; without
        /// this it warms the air inside.
        #[arg(long)]
        outside: bool,
    },
    /// Take a heatsink away.
    Unsink { name: String },
    /// Fix devices to a wall of the enclosure, which is then their
    /// heatsink. A device comes off any heatsink it was on.
    Fix {
        #[arg(required = true, value_name = "REF")]
        devices: Vec<String>,
    },
    /// Take devices off the wall.
    Unfix {
        #[arg(required = true, value_name = "REF")]
        devices: Vec<String>,
    },
}

/// What a run of a project's circuit found.
pub(crate) struct Ran {
    pub project: ProjectPath,
    /// The circuit at rest.
    pub rest: daudio_core::results::OperatingPoint,
    pub heat: Heat,
    pub thermal: Option<Thermal>,
    /// How the heat is marked on a drawing: the same wherever a part is
    /// shown.
    pub marks: daudio_core::mark::Marks,
    pub tried: Vec<String>,
}

/// The heat of a project's parts. The circuit is run at rest, and under
/// the kept signal unless `at_rest`: in the backend if it is running, so
/// that the window shows what was found, or here. `tries` are changes
/// to what is kept that are made for this answer only. The circuit at
/// rest is kept with the heat: it is what is laid over a picture.
pub(crate) async fn ran(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    at_rest: bool,
    tries: &[HeatOp],
) -> Result<Ran, Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let directory = store.directory(&project);
    let (kept, tried) = heat::changed(&heat::kept(&directory)?, &circuit, &catalogue, tries)?;
    let report = sim::analysed(projects, Some(&project), Which::Named("op".to_owned())).await?;
    let rest = report
        .at_rest()
        .ok_or("the analysis `op` did not give the circuit at rest")?;
    let under = match heat::analysis(&kept).filter(|_| !at_rest) {
        Some(analysis) => Some(
            sim::analysed(
                projects,
                Some(&project),
                Which::Settings(Box::new(analysis)),
            )
            .await?,
        ),
        None => None,
    };
    let found = heat::of(&circuit, &catalogue, &kept, &rest, under.as_ref());
    let thermal = heat::thermal(&directory, &circuit, &catalogue, &kept, &found);
    // A run made for this answer is of the circuit as it is.
    let marks = daudio_core::mark::marks(&circuit, &found, thermal.as_ref(), &kept, false);
    Ok(Ran {
        project,
        rest,
        heat: found,
        thermal,
        marks,
        tried,
    })
}

/// Changes what the project keeps, all or none. What each change did.
pub(crate) async fn edit(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    ops: &[HeatOp],
) -> Result<(ProjectPath, Vec<String>), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let said = heat::edit(&store.directory(&project), &circuit, &catalogue, ops)?;
    Ok((project, said))
}

/// The heat as a command and a tool say it, with what was only tried.
pub(crate) fn shown_text(
    project: &ProjectPath,
    found: &Heat,
    thermal: Option<&Thermal>,
    marks: &daudio_core::mark::Marks,
    tried: &[String],
) -> String {
    let mut text = format!("{project}:\n");
    if !tried.is_empty() {
        text.push_str(&format!("tried, not kept: {}\n", tried.join("; ")));
    }
    text.push_str(&found.text());
    if let Some(thermal) = thermal {
        text.push('\n');
        text.push_str(&thermal.text());
    }
    // Where a part is judged twice, which judgement a drawing shows.
    let marked = marks.text();
    if !marked.is_empty() {
        text.push('\n');
        text.push_str(&marked);
    }
    // What it comes to, as a drawing says it first.
    text.push_str(&format!("\nin short: {}\n", marks.verdict.text));
    text
}

pub async fn run(
    command: Option<HeatCommand>,
    target: Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    let chosen = target.project.as_ref();
    let op = match command.unwrap_or(HeatCommand::Show {
        at_rest: false,
        tries: Vec::new(),
    }) {
        HeatCommand::Show { at_rest, tries } => {
            let tries: Vec<HeatOp> = tries
                .iter()
                .map(|text| {
                    serde_json::from_str(text)
                        .map_err(|error| format!("`{text}` is not a change to try: {error}"))
                })
                .collect::<Result<_, _>>()?;
            let Ran {
                project,
                heat: found,
                thermal,
                marks,
                tried,
                ..
            } = ran(&projects, chosen, at_rest, &tries).await?;
            if target.json {
                println!(
                    "{:#}",
                    json!({ "project": project, "heat": found, "thermal": thermal,
                        "marks": marks, "tried": tried })
                );
            } else {
                print!(
                    "{}",
                    shown_text(&project, &found, thermal.as_ref(), &marks, &tried)
                );
            }
            // Something too hot is an answer, and also a failure to a
            // script that asks.
            return Ok(
                if found.over() || thermal.as_ref().is_some_and(Thermal::over) {
                    ExitCode::from(1)
                } else {
                    ExitCode::SUCCESS
                },
            );
        }
        HeatCommand::Ambient { celsius } => HeatOp::Ambient { celsius },
        HeatCommand::Signal {
            amplitude,
            frequency,
            levels,
            none,
        } => HeatOp::Signal {
            signal: amplitude.filter(|_| !none).map(|amplitude| Signal::Sine {
                frequency: frequency.as_str().into(),
                amplitude: amplitude.as_str().into(),
            }),
            levels,
        },
        HeatCommand::Sink {
            name,
            devices,
            part,
            rth,
            interface,
            outside,
        } => HeatOp::Sink(Sink {
            name,
            devices,
            part,
            rth,
            interface,
            outside,
        }),
        HeatCommand::Unsink { name } => HeatOp::Unsink { name },
        HeatCommand::Fix { devices } => HeatOp::Fix { devices },
        HeatCommand::Unfix { devices } => HeatOp::Unfix { devices },
    };
    let (project, said) = edit(&projects, chosen, &[op]).await?;
    if target.json {
        println!("{:#}", json!({ "project": project, "result": said }));
    } else {
        println!("{project}: {}", said.join("; "));
    }
    Ok(ExitCode::SUCCESS)
}
