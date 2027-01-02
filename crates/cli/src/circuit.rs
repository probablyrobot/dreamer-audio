//! `daudio circuit`: reading and changing a project's circuit, and
//! checking and tidying circuit files by path.
//!
//! Every change is a `CircuitOp`. It goes through the running backend, so
//! it can be undone and the pages follow; with no backend running it is
//! made on disk directly, by the same code.

use daudio_core::view::Overlays;
use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand, ValueEnum};
use daudio_core::ProjectPath;
use daudio_core::circuit::{Arrangement, Circuit, CircuitOp, Field, KINDS, Setting, Termination};
use daudio_core::scene::{self, Picture, Sheet};
use daudio_core::trial::TrialOp;
use daudio_server::circuits;
use daudio_server::client;
use daudio_server::git::Git;
use daudio_server::projects::{CIRCUIT_FILE, Repository, Store};
use daudio_server::render;
use serde_json::{Value, json};

use crate::projects::{Backend, backend, url_encoded, without_status};

type Failure = Box<dyn std::error::Error>;

#[derive(Args)]
pub struct Target {
    /// The project [default: the selected one]
    #[arg(long, global = true, value_name = "PATH")]
    project: Option<ProjectPath>,
    /// Refuse a change that adds a problem to the circuit.
    #[arg(long, global = true)]
    strict: bool,
    /// Print the answer as JSON.
    #[arg(long, global = true)]
    json: bool,
    /// The arrangement of the drawing a command is about: `staged`, by
    /// stage, which none given is, or `single`, the whole circuit on one
    /// sheet. For a change to the drawing, `lint` and `render`.
    #[arg(long, global = true, value_name = "NAME")]
    sheet: Option<String>,
}

impl Target {
    /// The arrangement asked for.
    pub(crate) fn arrangement(&self) -> Result<Arrangement, String> {
        Arrangement::named(self.sheet.as_deref())
    }

    pub(crate) fn project(&self) -> Option<&ProjectPath> {
        self.project.as_ref()
    }

    pub(crate) fn json(&self) -> bool {
        self.json
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum FieldName {
    Value,
    Model,
    Part,
    Stage,
}

/// `X,Y` in grid steps.
fn point(text: &str) -> Result<[i32; 2], String> {
    match numbers(text)?.as_slice() {
        [x, y] => Ok([*x, *y]),
        _ => Err(format!("`{text}` is not a point; write X,Y")),
    }
}

/// `X1,Y1,X2,Y2` in grid steps.
fn wire(text: &str) -> Result<[i32; 4], String> {
    match numbers(text)?.as_slice() {
        [x1, y1, x2, y2] => Ok([*x1, *y1, *x2, *y2]),
        _ => Err(format!("`{text}` is not a wire; write X1,Y1,X2,Y2")),
    }
}

fn numbers(text: &str) -> Result<Vec<i32>, String> {
    text.split(',')
        .map(|number| {
            number
                .trim()
                .parse()
                .map_err(|_| format!("`{number}` in `{text}` is not a whole number"))
        })
        .collect()
}

#[derive(Subcommand)]
pub enum CircuitCommand {
    /// Say what is wrong with the project's circuit, or with circuit
    /// files, naming the component and the field. Exits 1 if anything is.
    Check {
        #[arg(value_name = "FILE")]
        files: Vec<PathBuf>,
    },
    /// Rewrite circuit files in the one way they are written: keys in
    /// order, one component per line. A file that is not a circuit is
    /// left as it is.
    Format {
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
        /// Change nothing; exit 1 if a file would change.
        #[arg(long)]
        check: bool,
    },
    /// List the kinds of component and their pins.
    Kinds,
    /// Print the circuit briefly: components by stage, nets, controls,
    /// ports and probes. With a component or a net, that one in full.
    Read {
        item: Option<String>,
    },
    /// Add a component: `add R3 resistor 10k 1=vcc 2=out --stage gain`.
    Add {
        #[arg(value_name = "REF")]
        reference: String,
        kind: String,
        /// The value, and PIN=NET for each pin to connect.
        #[arg(value_name = "VALUE | PIN=NET")]
        rest: Vec<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        part: Option<String>,
        #[arg(long)]
        stage: Option<String>,
        #[arg(long, value_parser = point, value_name = "X,Y", allow_hyphen_values = true)]
        at: Option<[i32; 2]>,
        #[arg(long, default_value_t = 0)]
        rot: u16,
        #[arg(long)]
        mirror: bool,
    },
    /// Remove a component, with its control and any probe through it.
    Remove {
        #[arg(value_name = "REF")]
        reference: String,
    },
    /// Make a component another kind, in the same place:
    /// `replace Q1 jfet_n c=d b=g e=s --model J201`.
    Replace {
        #[arg(value_name = "REF")]
        reference: String,
        kind: String,
        /// The value, and OLD=NEW for each pin that changes its name.
        #[arg(value_name = "VALUE | OLD=NEW")]
        rest: Vec<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        part: Option<String>,
    },
    /// Set a component's value, model, part or stage; with nothing, clear it.
    Set {
        #[arg(value_name = "REF")]
        reference: String,
        field: FieldName,
        value: Option<String>,
    },
    /// Put pins on a net: `connect vcc R1.1 R2.1`.
    Connect {
        net: String,
        #[arg(required = true, value_name = "REF.PIN")]
        pins: Vec<String>,
    },
    /// Take pins off their nets.
    Disconnect {
        #[arg(required = true, value_name = "REF.PIN")]
        pins: Vec<String>,
    },
    /// Rename a net everywhere it is used.
    RenameNet {
        from: String,
        to: String,
        /// Join it into a net that exists.
        #[arg(long)]
        merge: bool,
    },
    /// Say what a net is: signal, supply or ground.
    NetClass {
        net: String,
        class: String,
    },
    /// Set a control: `control RV1 0.7 --name Volume`, `control SW1 on`.
    Control {
        #[arg(value_name = "REF")]
        reference: String,
        /// A rotation from 0 to 1, or a switch's position.
        setting: Option<String>,
        #[arg(long)]
        name: Option<String>,
        /// Remove the control instead.
        #[arg(long, conflicts_with_all = ["setting", "name"])]
        remove: bool,
        /// Try the position without storing it: runs are made with it
        /// and the panes show it, and `circuit.json` is as it was until
        /// `daudio circuit controls --keep`. Needs the backend.
        #[arg(long = "try", conflicts_with_all = ["name", "remove"], requires = "setting")]
        tried: bool,
    },
    /// The controls and where each stands: its stored position, and
    /// the one that is tried if one is. `--keep` stores what is tried;
    /// `--back` drops it, for one control (`--back RV1`) or all.
    Controls {
        #[arg(long, conflicts_with = "back")]
        keep: bool,
        #[arg(long, value_name = "REF", num_args = 0..=1, default_missing_value = "")]
        back: Option<String>,
    },
    /// Add a probe: on a net, between two, or through a component.
    AddProbe {
        name: String,
        #[arg(long)]
        net: Option<String>,
        #[arg(long)]
        minus: Option<String>,
        #[arg(long, value_name = "REF")]
        through: Option<String>,
        #[arg(long, value_parser = point, value_name = "X,Y", allow_hyphen_values = true)]
        at: Option<[i32; 2]>,
    },
    RemoveProbe {
        name: String,
    },
    /// Add an input, an output or a supply:
    /// `add-port in input in --source pickup --resistance 6k`.
    AddPort {
        name: String,
        /// input, output or supply
        kind: String,
        net: String,
        /// What drives an input: pickup, line or ideal.
        #[arg(long, value_name = "KIND")]
        source: Option<String>,
        /// What an output drives: resistive or speaker.
        #[arg(long, value_name = "KIND")]
        load: Option<String>,
        /// Of the source or load; of a supply, its own.
        #[arg(long)]
        resistance: Option<String>,
        #[arg(long)]
        inductance: Option<String>,
        #[arg(long)]
        capacitance: Option<String>,
        /// A speaker's: where its cone resonates, like 45Hz.
        #[arg(long)]
        resonance: Option<String>,
        /// A speaker's: its resonance's Q, like 3.1.
        #[arg(long)]
        q: Option<String>,
        /// A speaker's: the id of its record in the catalogue
        /// (`daudio parts add ID --kind speaker --param fs=75Hz ...`),
        /// whose figures are simulated where the load says none of its
        /// own.
        #[arg(long, value_name = "ID")]
        part: Option<String>,
        /// A supply's voltage.
        #[arg(long, allow_hyphen_values = true)]
        voltage: Option<String>,
        /// An input's: the largest its source gives, as a peak
        /// voltage, like 100m. A live model is held to ngspice at it,
        /// a tenth and a hundredth of it.
        #[arg(long)]
        level: Option<String>,
        #[arg(long, value_parser = point, value_name = "X,Y", allow_hyphen_values = true)]
        at: Option<[i32; 2]>,
        #[arg(long, default_value_t = 0)]
        rot: u16,
    },
    RemovePort {
        name: String,
    },
    /// Add a stage, last or before another.
    AddStage {
        id: String,
        name: String,
        #[arg(long, value_name = "ID")]
        before: Option<String>,
    },
    RenameStage {
        id: String,
        name: String,
    },
    /// Put the stages in this order.
    OrderStages {
        #[arg(required = true, value_name = "ID")]
        ids: Vec<String>,
    },
    /// Remove a stage; its components stay.
    RemoveStage {
        id: String,
    },
    /// Place a component, `port:NAME` or `probe:NAME`; with no point,
    /// take its place away.
    Move {
        item: String,
        #[arg(value_parser = point, value_name = "X,Y", allow_hyphen_values = true)]
        at: Option<[i32; 2]>,
    },
    /// Turn a component or `port:NAME`: 0, 90, 180 or 270.
    Rotate {
        item: String,
        rot: u16,
    },
    Mirror {
        #[arg(value_name = "REF")]
        reference: String,
        /// Undo the mirroring.
        #[arg(long)]
        off: bool,
    },
    /// Draw wires of a net: `wire b 15,20,16,20 16,17,16,20`.
    /// Before wires with a negative number, write `--`.
    Wire {
        net: String,
        #[arg(required = true, value_parser = wire, value_name = "X1,Y1,X2,Y2")]
        wires: Vec<[i32; 4]>,
    },
    Unwire {
        net: String,
        #[arg(required = true, value_parser = wire, value_name = "X1,Y1,X2,Y2")]
        wires: Vec<[i32; 4]>,
    },
    /// Draw the net's symbol (ground, rail or name) at a point.
    Flag {
        net: String,
        #[arg(value_parser = point, value_name = "X,Y", allow_hyphen_values = true)]
        at: [i32; 2],
        #[arg(long, default_value_t = 0)]
        rot: u16,
    },
    Unflag {
        net: String,
        #[arg(value_parser = point, value_name = "X,Y", allow_hyphen_values = true)]
        at: [i32; 2],
    },
    /// Place a component beside another without working out where:
    /// `place R4 right-of R3`, `place Q2 below Q1 --pin c --faces up`.
    Place {
        #[arg(value_name = "REF")]
        reference: String,
        /// right-of, left-of, above or below
        relation: String,
        /// The component it goes beside.
        of: String,
        /// Grid steps between the two [default: 1]
        #[arg(long)]
        gap: Option<i32>,
        /// Turn it so that this pin faces the way `--faces` says.
        #[arg(long, requires = "faces")]
        pin: Option<String>,
        /// up, down, left or right
        #[arg(long, requires = "pin")]
        faces: Option<String>,
    },
    /// Lay out the whole circuit, or one stage where it is: places,
    /// turns and wires. Replaces the ones there were.
    Tidy {
        #[arg(value_name = "STAGE")]
        stage: Option<String>,
    },
    /// Draw as wires the nets that have none, where that can be done
    /// well. Moves nothing.
    Route,
    /// Say what makes the drawing hard to read: overlaps, wires through
    /// symbols, too many crossings. Exits 1 if anything does.
    Lint,
    /// Make a picture of the circuit as the canvas draws it, with no
    /// window: `render --pdf booster.pdf`, `render --stage gain --png
    /// gain.png`. With no file, the SVG is printed.
    Render {
        /// Only this stage, by id or name.
        #[arg(long, value_name = "NAME")]
        stage: Option<String>,
        #[arg(long, value_name = "FILE")]
        svg: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        png: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        pdf: Option<PathBuf>,
        /// The canvas's colours instead of dark on white.
        #[arg(long)]
        dark: bool,
        /// Leave out the title block (project, revision, date).
        #[arg(long)]
        no_title: bool,
        /// Lay this over it: `voltages` (every net's at rest), `heat`
        /// (what each part dissipates and how warm it gets) or `classes`
        /// (signal nets fainter than supplies and the ground). May be
        /// given more than once. Voltages and heat run the circuit.
        #[arg(long, value_name = "NAME")]
        overlay: Vec<String>,
        /// Pixels to a grid step in a PNG.
        #[arg(long, value_name = "PIXELS", default_value_t = 20.0)]
        scale: f64,
    },
    /// Set the circuit's own name and description.
    Describe {
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
    },
    /// Say where the circuit came from, for one that is somebody
    /// else's. A transcription is unverified until `checked`.
    Origin {
        /// The address it was read at, or its title and author.
        source: String,
        /// It was read off a drawing, by hand: unverified until checked.
        /// Without this, it was read from a file the source gives.
        #[arg(long)]
        transcribed: bool,
    },
    /// Say what was held against the circuit's source and agreed, after
    /// a run: "Q2's collector at -4.6 V against -4.5 V".
    Checked {
        what: String,
    },
    /// Make several changes as one, all or none: a JSON list of
    /// operations from a file, or from standard input.
    Apply {
        file: Option<PathBuf>,
    },
    /// Take back the last change. Needs the running backend.
    Undo,
    /// Make again the change last taken back.
    Redo,
}

fn read(file: &PathBuf) -> Result<(String, Circuit), String> {
    let text = std::fs::read_to_string(file).map_err(|error| error.to_string())?;
    let circuit = Circuit::from_json(&text).map_err(|error| error.to_string())?;
    Ok((text, circuit))
}

fn run_files(command: CircuitCommand) -> ExitCode {
    let mut clean = true;
    match command {
        CircuitCommand::Check { files } => {
            for file in &files {
                match read(file) {
                    Err(error) => {
                        clean = false;
                        println!("{}: {error}", file.display());
                    }
                    Ok((_, circuit)) => {
                        let problems = circuit.problems();
                        clean &= problems.is_empty();
                        for problem in &problems {
                            println!("{}: {problem}", file.display());
                        }
                        if problems.is_empty() {
                            println!(
                                "{}: ok, {} components on {} nets",
                                file.display(),
                                circuit.components.len(),
                                circuit.used_nets().len()
                            );
                        }
                    }
                }
            }
        }
        CircuitCommand::Format { files, check } => {
            for file in &files {
                match read(file) {
                    Err(error) => {
                        clean = false;
                        eprintln!("{}: {error}", file.display());
                    }
                    Ok((text, circuit)) => {
                        let tidy = circuit.to_json();
                        if tidy == text {
                            continue;
                        }
                        if check {
                            clean = false;
                            println!("{}: would be rewritten", file.display());
                        } else if let Err(error) = std::fs::write(file, tidy) {
                            clean = false;
                            eprintln!("{}: {error}", file.display());
                        } else {
                            println!("{}: rewritten", file.display());
                        }
                    }
                }
            }
        }
        _ => unreachable!("only the commands that take files"),
    }
    if clean {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `REF.PIN`.
fn pin(text: &str) -> Result<(String, String), Failure> {
    match text.split_once('.') {
        Some((reference, pin)) if !reference.is_empty() && !pin.is_empty() => {
            Ok((reference.to_owned(), pin.to_owned()))
        }
        _ => Err(format!("`{text}` is not a pin; write REF.PIN, as in R1.2").into()),
    }
}

/// `A=B`, as written for pins.
type Pairs = Vec<(String, String)>;

/// A value and `A=B` pairs, in any order.
fn value_and_pairs(rest: Vec<String>) -> Result<(Option<String>, Pairs), Failure> {
    let mut value = None;
    let mut pairs = Vec::new();
    for word in rest {
        match word.split_once('=') {
            Some((a, b)) => pairs.push((a.to_owned(), b.to_owned())),
            None if value.is_none() => value = Some(word),
            None => {
                return Err(format!(
                    "`{word}` is a second value; a component has one, and a pin is written PIN=NET"
                )
                .into());
            }
        }
    }
    Ok((value, pairs))
}

/// The operations a command stands for.
fn operations(command: CircuitCommand) -> Result<Vec<CircuitOp>, Failure> {
    Ok(match command {
        CircuitCommand::Add {
            reference,
            kind,
            rest,
            model,
            part,
            stage,
            at,
            rot,
            mirror,
        } => {
            let (value, pairs) = value_and_pairs(rest)?;
            // `PIN=-` leaves the pin open.
            let pins: BTreeMap<String, Option<String>> = pairs
                .into_iter()
                .map(|(pin, net)| (pin, (net != "-").then_some(net)))
                .collect();
            vec![CircuitOp::Add {
                reference,
                kind,
                value,
                model,
                part,
                pins,
                stage,
                at,
                rot,
                mirror,
            }]
        }
        CircuitCommand::Remove { reference } => vec![CircuitOp::Remove { reference }],
        CircuitCommand::Replace {
            reference,
            kind,
            rest,
            model,
            part,
        } => {
            let (value, pairs) = value_and_pairs(rest)?;
            vec![CircuitOp::Replace {
                reference,
                kind,
                value,
                model,
                part,
                pins: pairs.into_iter().collect(),
            }]
        }
        CircuitCommand::Set {
            reference,
            field,
            value,
        } => vec![CircuitOp::Set {
            reference,
            field: match field {
                FieldName::Value => Field::Value,
                FieldName::Model => Field::Model,
                FieldName::Part => Field::Part,
                FieldName::Stage => Field::Stage,
            },
            value,
        }],
        CircuitCommand::Connect { net, pins } => pins
            .iter()
            .map(|text| {
                let (reference, pin) = pin(text)?;
                Ok(CircuitOp::Connect {
                    reference,
                    pin,
                    net: net.clone(),
                })
            })
            .collect::<Result<_, Failure>>()?,
        CircuitCommand::Disconnect { pins } => pins
            .iter()
            .map(|text| {
                let (reference, pin) = pin(text)?;
                Ok(CircuitOp::Disconnect { reference, pin })
            })
            .collect::<Result<_, Failure>>()?,
        CircuitCommand::RenameNet { from, to, merge } => {
            vec![CircuitOp::RenameNet { from, to, merge }]
        }
        CircuitCommand::NetClass { net, class } => vec![CircuitOp::NetClass { net, class }],
        CircuitCommand::Control {
            reference, remove, ..
        } if remove => vec![CircuitOp::RemoveControl { reference }],
        CircuitCommand::Control {
            reference,
            setting,
            name,
            ..
        } => vec![CircuitOp::Control {
            reference,
            name,
            setting: setting.map(setting_of),
        }],
        CircuitCommand::AddProbe {
            name,
            net,
            minus,
            through,
            at,
        } => vec![CircuitOp::AddProbe {
            name,
            net,
            minus,
            through,
            at,
        }],
        CircuitCommand::RemoveProbe { name } => vec![CircuitOp::RemoveProbe { name }],
        CircuitCommand::AddPort {
            name,
            kind,
            net,
            source,
            load,
            resistance,
            inductance,
            capacitance,
            resonance,
            q,
            part,
            voltage,
            level,
            at,
            rot,
        } => {
            if source.is_some() && load.is_some() {
                return Err("a port has a source or a load, not both".into());
            }
            // With a source or a load, the R, L and C are its; without, a
            // resistance is the supply's own.
            let terminated = source.is_some() || load.is_some();
            if !terminated && (inductance.is_some() || capacitance.is_some()) {
                return Err(
                    "say what the inductance or capacitance is of: --source or --load".into(),
                );
            }
            if load.as_deref() != Some("speaker") && (resonance.is_some() || q.is_some()) {
                return Err("only a speaker has a resonance and a q: --load speaker".into());
            }
            if load.as_deref() != Some("speaker") && part.is_some() {
                return Err("only a speaker is a part of the catalogue: --load speaker".into());
            }
            let termination = |kind: Option<String>| {
                kind.map(|kind| Termination {
                    kind,
                    resistance: resistance.clone(),
                    inductance: inductance.clone(),
                    capacitance: capacitance.clone(),
                    resonance: resonance.clone(),
                    q: q.clone(),
                    part: part.clone(),
                })
            };
            vec![CircuitOp::AddPort {
                name,
                kind,
                net,
                source: termination(source),
                load: termination(load),
                voltage,
                resistance: if terminated { None } else { resistance.clone() },
                level,
                at,
                rot,
            }]
        }
        CircuitCommand::RemovePort { name } => vec![CircuitOp::RemovePort { name }],
        CircuitCommand::AddStage { id, name, before } => {
            vec![CircuitOp::AddStage { id, name, before }]
        }
        CircuitCommand::RenameStage { id, name } => vec![CircuitOp::RenameStage { id, name }],
        CircuitCommand::OrderStages { ids } => vec![CircuitOp::OrderStages { ids }],
        CircuitCommand::RemoveStage { id } => vec![CircuitOp::RemoveStage { id }],
        CircuitCommand::Move { item, at } => vec![CircuitOp::Move {
            item,
            at,
            sheet: None,
        }],
        CircuitCommand::Rotate { item, rot } => vec![CircuitOp::Rotate {
            item,
            rot,
            sheet: None,
        }],
        CircuitCommand::Mirror { reference, off } => vec![CircuitOp::Mirror {
            reference,
            mirror: !off,
            sheet: None,
        }],
        CircuitCommand::Wire { net, wires } => vec![CircuitOp::Wire {
            net,
            wires,
            sheet: None,
        }],
        CircuitCommand::Unwire { net, wires } => vec![CircuitOp::Unwire {
            net,
            wires,
            sheet: None,
        }],
        CircuitCommand::Flag { net, at, rot } => vec![CircuitOp::Flag {
            net,
            at,
            rot,
            sheet: None,
        }],
        CircuitCommand::Unflag { net, at } => vec![CircuitOp::Unflag {
            net,
            at,
            sheet: None,
        }],
        CircuitCommand::Describe { name, description } => {
            vec![CircuitOp::Describe { name, description }]
        }
        CircuitCommand::Place {
            reference,
            relation,
            of,
            gap,
            pin,
            faces,
        } => vec![CircuitOp::Place {
            reference,
            relation: relation.replace('-', "_"),
            of,
            gap,
            pin,
            faces,
            sheet: None,
        }],
        CircuitCommand::Tidy { stage } => vec![CircuitOp::Tidy { stage, sheet: None }],
        CircuitCommand::Route => vec![CircuitOp::Route { sheet: None }],
        CircuitCommand::Origin {
            source,
            transcribed,
        } => vec![CircuitOp::Origin {
            source,
            how: if transcribed { "transcribed" } else { "file" }.to_owned(),
        }],
        CircuitCommand::Checked { what } => vec![CircuitOp::Checked { what }],
        CircuitCommand::Apply { file } => {
            let text = match file.as_deref() {
                Some(file) if file != Path::new("-") => std::fs::read_to_string(file)
                    .map_err(|error| format!("{}: {error}", file.display()))?,
                _ => {
                    let mut text = String::new();
                    std::io::stdin().read_to_string(&mut text)?;
                    text
                }
            };
            serde_json::from_str(&text)
                .map_err(|error| format!("that is not a list of operations: {error}"))?
        }
        _ => unreachable!("only the commands that change the circuit"),
    })
}

/// The circuit file of a project when no backend runs to ask.
fn file_on_disk(
    store: &daudio_server::projects::Store,
    project: Option<&ProjectPath>,
) -> Result<(ProjectPath, PathBuf), Failure> {
    let Some(project) = project else {
        return Err(
            "no backend is running to say which project is selected; name one with --project"
                .into(),
        );
    };
    store.must_be_project(project)?;
    Ok((project.clone(), store.directory(project).join(CIRCUIT_FILE)))
}

/// Prints what a change did: a line for each operation, then what the
/// checks find.
fn report(answer: &Value, as_json: bool) {
    if as_json {
        println!("{answer:#}");
        return;
    }
    for change in answer["changes"].as_array().into_iter().flatten() {
        println!("{}", change.as_str().unwrap_or_default());
    }
    for problem in answer["problems"].as_array().into_iter().flatten() {
        println!(
            "problem: {}: {}",
            problem["at"].as_str().unwrap_or_default(),
            problem["message"].as_str().unwrap_or_default()
        );
    }
}

/// A project's circuit as text: briefly, or one component or net in full.
/// Answers with the project it read.
pub(crate) async fn read_text(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    item: Option<&str>,
) -> Result<(String, String), Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let mut query = Vec::new();
            if let Some(project) = chosen {
                query.push(format!("project={}", url_encoded(&project.to_string())));
            }
            if let Some(item) = item {
                query.push(format!("item={}", url_encoded(item)));
            }
            let path = format!("/api/circuit/summary?{}", query.join("&"));
            let answer = client::get(&info, &path).await.map_err(without_status)?;
            Ok((
                answer["project"].as_str().unwrap_or_default().to_owned(),
                answer["text"].as_str().unwrap_or_default().to_owned(),
            ))
        }
        Backend::None(store) => {
            let (project, file) = file_on_disk(&store, chosen)?;
            let (_, circuit) = circuits::read(&file)?;
            let text = match item {
                None => circuit.summary(),
                Some(item) => circuit.detail(item).ok_or_else(|| {
                    format!("there is no component or net `{item}` in `{project}`")
                })?,
            };
            Ok((project.to_string(), text))
        }
    }
}

/// What the checks find in a project's circuit: the project, and a line
/// for each problem.
/// A number is a rotation; anything else a switch's position.
pub(crate) fn setting_of(text: String) -> Setting {
    match text.parse::<f64>() {
        Ok(turn) => Setting::Rotation(turn),
        Err(_) => Setting::Position(text),
    }
}

/// A project's controls, after a change to what is tried if one is
/// given: what `/api/controls` answers. Without a backend nothing is
/// tried, and only the stored positions can be said.
pub(crate) async fn controls(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    op: Option<&TrialOp>,
) -> Result<Value, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => match op {
            None => {
                let query = chosen.map_or_else(String::new, |project| {
                    format!("?project={}", url_encoded(&project.to_string()))
                });
                Ok(client::get(&info, &format!("/api/controls{query}"))
                    .await
                    .map_err(without_status)?)
            }
            Some(op) => {
                let mut body = json!(op);
                if let Some(project) = chosen {
                    body["project"] = json!(project);
                }
                Ok(client::post(&info, "/api/controls", &body)
                    .await
                    .map_err(without_status)?)
            }
        },
        Backend::None(store) => {
            if op.is_some() {
                return Err(
                    "a position is tried in the running backend, and none is running: start \
                     it with `daudio up`, or store the position with `daudio circuit control`"
                        .into(),
                );
            }
            let (project, file) = file_on_disk(&store, chosen)?;
            let (_, circuit) = circuits::read(&file)?;
            let knobs = daudio_core::trial::knobs(&circuit, &daudio_core::trial::Positions::new());
            Ok(json!({
                "project": project,
                "tried": false,
                "text": daudio_core::trial::text(&knobs),
                "controls": knobs,
            }))
        }
    }
}

/// What to say of the controls after a command.
pub(crate) fn controls_text(answer: &Value) -> String {
    let mut text = format!(
        "{}:\n{}",
        answer["project"].as_str().unwrap_or_default(),
        answer["text"].as_str().unwrap_or_default()
    );
    if answer["kept"] == json!(true) {
        text.push_str("the positions that were tried are stored in circuit.json\n");
    }
    text
}

fn said_controls(answer: &Value, as_json: bool) {
    if as_json {
        println!("{answer:#}");
    } else {
        print!("{}", controls_text(answer));
    }
}

pub(crate) async fn problems(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(String, Vec<String>), Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let query = chosen.map_or_else(String::new, |project| {
                format!("?project={}", url_encoded(&project.to_string()))
            });
            let answer = client::get(&info, &format!("/api/circuit{query}"))
                .await
                .map_err(without_status)?;
            if let Some(error) = answer["error"].as_str() {
                return Err(format!("the circuit cannot be read: {error}").into());
            }
            let found = answer["problems"].as_array().into_iter().flatten();
            Ok((
                answer["project"].as_str().unwrap_or_default().to_owned(),
                found
                    .map(|problem| {
                        format!(
                            "{}: {}",
                            problem["at"].as_str().unwrap_or_default(),
                            problem["message"].as_str().unwrap_or_default()
                        )
                    })
                    .collect(),
            ))
        }
        Backend::None(store) => {
            let (project, file) = file_on_disk(&store, chosen)?;
            let (_, circuit) = circuits::read(&file)?;
            let found = circuit.problems().iter().map(ToString::to_string).collect();
            Ok((project.to_string(), found))
        }
    }
}

/// What makes a project's drawing hard to read: the project, and a line
/// for each finding.
pub(crate) async fn findings(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    arrangement: Arrangement,
) -> Result<(String, Vec<String>), Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let query = chosen.map_or_else(String::new, |project| {
                format!("&project={}", url_encoded(&project.to_string()))
            });
            let answer = client::get(
                &info,
                &format!("/api/circuit?sheet={}{query}", arrangement.name()),
            )
            .await
            .map_err(without_status)?;
            if let Some(error) = answer["error"].as_str() {
                return Err(format!("the circuit cannot be read: {error}").into());
            }
            let found = answer["lint"].as_array().into_iter().flatten();
            Ok((
                answer["project"].as_str().unwrap_or_default().to_owned(),
                found
                    .map(|finding| {
                        format!(
                            "{}: {}",
                            finding["at"].as_str().unwrap_or_default(),
                            finding["message"].as_str().unwrap_or_default()
                        )
                    })
                    .collect(),
            ))
        }
        Backend::None(store) => {
            let (project, file) = file_on_disk(&store, chosen)?;
            let (_, circuit) = circuits::read(&file)?;
            let found = daudio_core::layout::lint(&circuit.arranged(arrangement));
            Ok((
                project.to_string(),
                found.iter().map(ToString::to_string).collect(),
            ))
        }
    }
}

/// How a picture is wanted.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wanted<'a> {
    /// Which arrangement of the drawing.
    pub arrangement: Arrangement,
    pub stage: Option<&'a str>,
    pub dark: bool,
    pub title: bool,
    /// The day the title block says; today's when none is given.
    pub day: Option<&'a str>,
    /// What is laid over it; voltages and heat run the circuit.
    pub overlays: Overlays,
}

/// The picture of a project's circuit: the project and the picture. It
/// is made here from the file; a running backend only says which project
/// is selected.
pub(crate) async fn pictured(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    wanted: Wanted<'_>,
) -> Result<(ProjectPath, Picture), Failure> {
    let (store, project, circuit) = on_disk(projects, chosen).await?;
    if wanted.arrangement == Arrangement::Single && wanted.stage.is_some() {
        return Err("the single sheet has no stage to show alone: leave the stage out".into());
    }
    let circuit = circuit.arranged(wanted.arrangement);
    let mut items = Vec::new();
    let mut marks = None;
    if wanted.overlays.needs_a_run() {
        let ran = crate::heat::ran(projects, Some(&project), false, &[]).await?;
        let warnings = daudio_core::results::warnings(&circuit, &ran.rest);
        items = scene::overlay(&circuit, &ran.rest, &warnings);
        items.extend(scene::heat(&circuit, &ran.marks));
        marks = Some(ran.marks);
    }
    picture_of(&store, &project, &circuit, wanted, &items, marks.as_ref())
}

/// A project's circuit as its file has it, read here. A running backend
/// only says which project is selected.
pub(crate) async fn on_disk(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(Store, ProjectPath, Circuit), Failure> {
    let (store, project) = match backend(projects).await? {
        Backend::None(store) => {
            let (project, _) = file_on_disk(&store, chosen)?;
            (store, project)
        }
        Backend::Running(info) => {
            let project = match chosen {
                Some(project) => project.clone(),
                None => {
                    let answer = client::get(&info, "/api/circuit")
                        .await
                        .map_err(without_status)?;
                    serde_json::from_value(answer["project"].clone())?
                }
            };
            let Some(repository) = Repository::open(projects)? else {
                return Err(format!("{} is not a projects repository", projects.display()).into());
            };
            (Store::new(repository), project)
        }
    };
    store.must_be_project(&project)?;
    let (_, circuit) = circuits::read(&store.directory(&project).join(CIRCUIT_FILE))?;
    Ok((store, project, circuit))
}

fn picture_of(
    store: &Store,
    project: &ProjectPath,
    circuit: &Circuit,
    wanted: Wanted<'_>,
    items: &[scene::Item],
    marks: Option<&daudio_core::mark::Marks>,
) -> Result<(ProjectPath, Picture), Failure> {
    let stage = match wanted.stage {
        None => None,
        Some(name) => Some(
            circuit
                .stages
                .iter()
                .find(|stage| stage.id == name || stage.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| {
                    let ids: Vec<&str> = circuit.stages.iter().map(|s| s.id.as_str()).collect();
                    if ids.is_empty() {
                        format!("there is no stage `{name}` in `{project}`; it has no stages")
                    } else {
                        format!(
                            "there is no stage `{name}` in `{project}`; its stages are {}",
                            ids.join(", ")
                        )
                    }
                })?,
        ),
    };
    let block = wanted.title.then(|| {
        let day = wanted.day.map_or_else(crate::buying::today, str::to_owned);
        render::title_block_on(
            &Git::new(),
            store,
            project,
            circuit,
            stage.map(|stage| stage.name.as_str()),
            &day,
        )
    });
    let picture = scene::picture_with(
        circuit,
        &Sheet {
            stage: stage.map(|stage| stage.id.as_str()),
            palette: if wanted.dark {
                scene::DARK
            } else {
                scene::PAPER
            },
            title: block.as_ref(),
        },
        &scene::Over {
            items,
            voltages: wanted.overlays.voltages,
            heat: wanted.overlays.heat,
            marks,
            classes: wanted.overlays.classes,
        },
    )?;
    Ok((project.clone(), picture))
}

/// Makes changes to a project's circuit, all or none: through the backend
/// if one runs, else on disk. Answers as the backend does.
pub(crate) async fn change(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    ops: &[CircuitOp],
    strict: bool,
) -> Result<Value, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let body = json!({ "project": chosen, "ops": ops, "strict": strict });
            Ok(client::post(&info, "/api/circuit/edit", &body)
                .await
                .map_err(without_status)?)
        }
        Backend::None(store) => {
            let (project, file) = file_on_disk(&store, chosen)?;
            let made = circuits::edit(&file, ops, strict)?;
            Ok(json!({
                "project": project,
                "changes": made.changes,
                "problems": made.problems,
                "changed": made.before != made.after,
            }))
        }
    }
}

/// Takes the last change back, or with `again` makes it again.
pub(crate) async fn step(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    again: bool,
) -> Result<Value, Failure> {
    let word = if again { "redo" } else { "undo" };
    let Backend::Running(info) = backend(projects).await? else {
        return Err(format!(
            "{word} needs the running backend, which remembers the changes made through it; \
             `git diff` shows what changed since the last commit"
        )
        .into());
    };
    client::post(
        &info,
        &format!("/api/circuit/{word}"),
        &json!({ "project": chosen }),
    )
    .await
    .map_err(without_status)
}

/// The kinds of component, one a line, with their pins.
pub(crate) fn kinds_text() -> String {
    let mut text = String::new();
    for kind in &KINDS {
        let mut pins = kind.pins.join(" ");
        if !kind.optional_pins.is_empty() {
            pins.push_str(&format!(" [{}]", kind.optional_pins.join(" ")));
        }
        text.push_str(&format!("{:<16} {pins}\n", kind.name));
    }
    text
}

pub async fn run(
    command: CircuitCommand,
    target: Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let of_files = match &command {
        CircuitCommand::Check { files } => !files.is_empty(),
        CircuitCommand::Format { .. } => true,
        _ => false,
    };
    if of_files {
        return Ok(run_files(command));
    }
    if target.sheet.is_some() {
        target.arrangement()?;
        let of_drawing = matches!(
            command,
            CircuitCommand::Lint
                | CircuitCommand::Render { .. }
                | CircuitCommand::Move { .. }
                | CircuitCommand::Rotate { .. }
                | CircuitCommand::Mirror { .. }
                | CircuitCommand::Wire { .. }
                | CircuitCommand::Unwire { .. }
                | CircuitCommand::Flag { .. }
                | CircuitCommand::Unflag { .. }
                | CircuitCommand::Place { .. }
                | CircuitCommand::Tidy { .. }
                | CircuitCommand::Route
        );
        if !of_drawing {
            return Err(
                "--sheet goes with a change to the drawing (move, rotate, mirror, wire, unwire, \
                 flag, unflag, place, tidy, route), with `lint` and with `render`"
                    .into(),
            );
        }
    }
    if matches!(command, CircuitCommand::Kinds) {
        print!("{}", kinds_text());
        return Ok(ExitCode::SUCCESS);
    }
    let projects = projects?;
    let chosen = target.project.as_ref();
    match command {
        CircuitCommand::Check { .. } => {
            let (project, found) = problems(&projects, chosen).await?;
            if target.json {
                println!("{:#}", json!({ "project": project, "problems": found }));
            } else if found.is_empty() {
                println!("{project}: ok");
            } else {
                for problem in &found {
                    println!("{project}: {problem}");
                }
            }
            if !found.is_empty() {
                return Ok(ExitCode::FAILURE);
            }
        }
        CircuitCommand::Render {
            stage,
            svg,
            png,
            pdf,
            dark,
            no_title,
            overlay,
            scale,
        } => {
            if !(1.0..=200.0).contains(&scale) {
                return Err("--scale is pixels to a grid step, from 1 to 200".into());
            }
            let wanted = Wanted {
                arrangement: target.arrangement()?,
                stage: stage.as_deref(),
                dark,
                title: !no_title,
                day: None,
                overlays: Overlays::named("schematic", &overlay)?,
            };
            let (project, picture) = pictured(&projects, chosen, wanted).await?;
            let mut wrote = Vec::new();
            let mut write = |file: &PathBuf, bytes: &[u8]| -> Result<(), Failure> {
                std::fs::write(file, bytes)
                    .map_err(|error| format!("{} cannot be written: {error}", file.display()))?;
                wrote.push(file.display().to_string());
                Ok(())
            };
            if let Some(file) = &svg {
                write(file, picture.svg.as_bytes())?;
            }
            if let Some(file) = &png {
                write(file, &render::png(&picture, scale, render::LONGEST)?.bytes)?;
            }
            if let Some(file) = &pdf {
                write(file, &render::pdf(&picture)?)?;
            }
            if wrote.is_empty() {
                print!("{}", picture.svg);
            } else if target.json {
                println!("{:#}", json!({ "project": project, "files": wrote }));
            } else {
                for file in &wrote {
                    println!("{project}: wrote {file}");
                }
            }
        }
        CircuitCommand::Lint => {
            let (project, found) = findings(&projects, chosen, target.arrangement()?).await?;
            if target.json {
                println!("{:#}", json!({ "project": project, "findings": found }));
            } else if found.is_empty() {
                println!("{project}: reads well");
            } else {
                for finding in &found {
                    println!("{project}: {finding}");
                }
            }
            if !found.is_empty() {
                return Ok(ExitCode::FAILURE);
            }
        }
        CircuitCommand::Read { item } => {
            let (_, text) = read_text(&projects, chosen, item.as_deref()).await?;
            if target.json {
                println!("{:#}", json!({ "text": text }));
            } else {
                print!("{text}");
            }
        }
        CircuitCommand::Undo | CircuitCommand::Redo => {
            let again = matches!(command, CircuitCommand::Redo);
            let answer = step(&projects, chosen, again).await?;
            if !target.json {
                println!("{}:", if again { "made again" } else { "took back" });
            }
            report(&answer, target.json);
        }
        CircuitCommand::Control {
            reference,
            setting: Some(setting),
            tried: true,
            ..
        } => {
            let op = TrialOp::Set {
                reference,
                setting: setting_of(setting),
            };
            let answer = controls(&projects, chosen, Some(&op)).await?;
            said_controls(&answer, target.json);
        }
        CircuitCommand::Controls { keep, back } => {
            let op = match (keep, back) {
                (true, _) => Some(TrialOp::Keep),
                (false, Some(reference)) => Some(TrialOp::Back {
                    reference: (!reference.is_empty()).then_some(reference),
                }),
                (false, None) => None,
            };
            let answer = controls(&projects, chosen, op.as_ref()).await?;
            said_controls(&answer, target.json);
        }
        command => {
            let mut ops = operations(command)?;
            if let Some(sheet) = &target.sheet {
                target.arrangement()?;
                ops = ops
                    .into_iter()
                    .map(|op| op.on_sheet(Some(sheet.clone())))
                    .collect::<Result<_, _>>()?;
            }
            let answer = change(&projects, chosen, &ops, target.strict).await?;
            report(&answer, target.json);
        }
    }
    Ok(ExitCode::SUCCESS)
}
