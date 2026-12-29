//! `daudio import`: bringing a circuit in from somebody else's file. The
//! file is read by `daudio-core`; what it gives is made through the same
//! writers as everything else: the circuit by its operations, the models
//! by the library's import, the file itself as a reference of the project.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Subcommand;
use daudio_core::ProjectPath;
use daudio_core::circuit::{CircuitOp, Field};
use daudio_core::import::{Asked, Read, kicad, ltspice, spice};
use daudio_core::reference::What;
use daudio_server::models::Import;
use daudio_server::refs::New;
use serde_json::{Value, json};

use crate::{circuit, models, parts, refs};

type Failure = Box<dyn std::error::Error>;

pub(crate) const ABOUT: &str = "Reads a SPICE netlist into the project's circuit, which must \
    be empty: resistors, capacitors, inductors and their couplings, diodes, transistors, \
    subcircuits and sources, with .param, .model and .subckt. Two resistors a parameter moves \
    against each other become a potentiometer, closely coupled inductors a transformer, a \
    source to the ground a supply or the input; each is said. What cannot be taken (a \
    behavioural or controlled source, an .include) is said by name and line, and the rest is \
    taken. A model the file only names is looked for in the library; one the file defines is \
    brought into the library, which needs the backend and ngspice; one that is nowhere is \
    listed to be found. A model whose kind nothing settles needs it said (`TL072=opamp`). The \
    circuit is cut into stages along the signal's way and laid out; look at it and tidy from \
    there. The file is kept in the project's refs/, with the address it came from if one is \
    given.";

pub(crate) const ABOUT_LTSPICE: &str = "Reads an LTspice schematic (.asc) into the project's \
    circuit, which must be empty. Its symbols, wires, flags and directives are read as the \
    netlist LTspice would make of them, and that is taken as `import spice` takes a netlist: \
    the same parts, the same potentiometers, transformers, supplies and input recognised and \
    said, the same models looked for, brought in or listed to be found. Each part is put \
    where the file has it, turned the way the file turns it, on our grid; the wires are drawn \
    again, since our symbols are not the size of LTspice's. The symbols that come with \
    LTspice and that an audio circuit is drawn with are known (resistors, capacitors, \
    inductors, diodes, transistors, sources, the triode, tetrode and pentode, opamp, opamp2, \
    UniversalOpamp2); any other is somebody's own, and its pins are in its .asy file: give \
    that file, or what is drawn with it is left out and said. What LTspice alone has (a \
    behavioural source, a switch, a part's series resistance, a device with no model chosen) \
    is said and not guessed. One sheet is read. The file is kept in the project's refs/.";

pub(crate) const ABOUT_KICAD: &str = "Reads a KiCad schematic (.kicad_sch) into the project's \
    circuit, which must be empty. A schematic holds the symbols it is drawn with, so nothing of \
    KiCad's libraries is needed. Wires, junctions and labels make the nets; a power symbol \
    names one everywhere, GND the ground (--ground says another net is), and one whose name \
    says a voltage (+9V, -15V) is a supply of that voltage; one whose name says none (VCC, B+) \
    is a rail that needs its port. The sheets inside it are read from the files beside it, each joined \
    through its pins, and each sheet is a stage. A symbol is a drawing and not a kind of \
    component: the kind is worked out from its pins' names, its reference and what its library \
    calls it (resistors, capacitors, inductors, potentiometers, diodes, transistors, \
    operational amplifiers by their sections, triodes and pentodes). What that does not settle \
    (a connector, a switch, a regulator, a transistor of which nothing says the kind) is \
    listed with the nets it was on, and left out. A value is read however it was typed (10K, \
    100nF, 4k7). A part whose value names a model of the library gets it; one that names \
    another is listed to be found. A maker's part number in a symbol's fields goes into the \
    parts catalogue, which needs the backend, and the component is that part. Each part is put \
    where the file has it and the wires are drawn again. The files are kept in the project's \
    refs/.";

/// The form of the file that is brought in.
pub(crate) enum Form<'a> {
    /// With the files of its sheets read from beside it.
    Kicad,
    Spice,
    /// With the symbol files that came with the schematic.
    Ltspice {
        symbols: &'a [PathBuf],
    },
}

#[derive(Subcommand)]
pub enum ImportCommand {
    /// Read a KiCad schematic into a project with no circuit yet.
    #[command(after_help = ABOUT_KICAD)]
    Kicad {
        /// The schematic: the first sheet, if it has several.
        file: PathBuf,
        /// The net the signal comes in on, where the file does not show it.
        #[arg(long, value_name = "NET")]
        input: Option<String>,
        /// The net it goes out on.
        #[arg(long, value_name = "NET")]
        output: Option<String>,
        /// The net that is the ground, where it is not called GND.
        #[arg(long, value_name = "NET")]
        ground: Option<String>,
        /// The kind of component a part is, where its symbol does not
        /// say: `J201=jfet_n`.
        #[arg(long = "as", value_name = "VALUE=KIND")]
        kinds: Vec<String>,
        /// What to call the circuit, if not by the file's name.
        #[arg(long)]
        name: Option<String>,
        /// The address the file was fetched from: https://...
        #[arg(long, value_name = "ADDRESS")]
        source: Option<String>,
        /// Say what would be made, and make nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Read an LTspice schematic into a project with no circuit yet.
    #[command(after_help = ABOUT_LTSPICE)]
    Ltspice {
        file: PathBuf,
        /// The file of a symbol the schematic uses that is not one of
        /// LTspice's own: TL072.asy. May be given more than once.
        #[arg(long = "symbol", value_name = "FILE")]
        symbols: Vec<PathBuf>,
        /// The net the signal comes in on, where the file does not show it.
        #[arg(long, value_name = "NET")]
        input: Option<String>,
        /// The net it goes out on.
        #[arg(long, value_name = "NET")]
        output: Option<String>,
        /// The kind of component a model is a model of: `TL072=opamp`.
        #[arg(long = "as", value_name = "MODEL=KIND")]
        kinds: Vec<String>,
        /// What to call the circuit, if not by the file's name.
        #[arg(long)]
        name: Option<String>,
        /// The address the file was fetched from: https://...
        #[arg(long, value_name = "ADDRESS")]
        source: Option<String>,
        /// Say what would be made, and make nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Read a SPICE netlist into a project with no circuit yet.
    #[command(after_help = ABOUT)]
    Spice {
        file: PathBuf,
        /// The node the signal comes in on, where the file does not show it.
        #[arg(long, value_name = "NODE")]
        input: Option<String>,
        /// The node it goes out on.
        #[arg(long, value_name = "NODE")]
        output: Option<String>,
        /// The kind of component a model is a model of: `TL072=opamp`.
        #[arg(long = "as", value_name = "MODEL=KIND")]
        kinds: Vec<String>,
        /// What to call the circuit, if not by the file's title.
        #[arg(long)]
        name: Option<String>,
        /// The address the file was fetched from: https://...
        #[arg(long, value_name = "ADDRESS")]
        source: Option<String>,
        /// Say what would be made, and make nothing.
        #[arg(long)]
        dry_run: bool,
    },
}

/// What bringing a file in did.
pub(crate) struct Imported {
    pub project: ProjectPath,
    pub file: String,
    pub read: Read,
    pub dry: bool,
    /// What the library said of each model that was brought in, or why
    /// it was not.
    pub models: Vec<String>,
    /// What the catalogue said of each part the file names by its
    /// maker's number.
    pub parts: Vec<String>,
    /// The files of the sheets that were read with it.
    pub sheets: Vec<PathBuf>,
    /// Where the file is kept.
    pub kept: Option<String>,
    pub problems: Vec<String>,
}

impl Imported {
    pub(crate) fn json(&self) -> Value {
        json!({
            "project": self.project,
            "file": self.file,
            "name": self.read.name,
            "made": !self.dry,
            "notes": self.read.notes,
            "left": self.read.left,
            "needs": self.read.needs,
            "names": self.read.names,
            "models": self.models,
            "parts": self.parts,
            "kept": self.kept,
            "problems": self.problems,
        })
    }

    pub(crate) fn text(&self) -> String {
        let read = &self.read;
        let count = |op: &str| {
            read.ops
                .iter()
                .filter(|one| serde_json::to_value(one).is_ok_and(|value| value["op"] == op))
                .count()
        };
        let some =
            |many: usize, one: &str| format!("{many} {one}{}", if many == 1 { "" } else { "s" });
        let mut text = format!(
            "{}: {} {} from {}\n{}, {}, {}, {}\n",
            self.project,
            if self.dry { "would read" } else { "read" },
            read.name,
            self.file,
            some(count("add"), "component"),
            some(count("add_stage"), "stage"),
            some(count("control"), "control"),
            some(count("add_port"), "port"),
        );
        let mut section = |title: &str, lines: &[String]| {
            if !lines.is_empty() {
                let _ = writeln!(text, "{title}:");
                for line in lines {
                    let _ = writeln!(text, "  {line}");
                }
            }
        };
        section("taken", &read.notes);
        section("left out", &read.left);
        section("to find", &read.needs);
        section("models", &self.models);
        section("parts", &self.parts);
        if !read.names.is_empty() {
            let mut called: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
            for (theirs, ours) in &read.names {
                called.entry(ours).or_default().push(theirs);
            }
            let mut said: Vec<(&str, String)> = called
                .into_iter()
                .map(|(ours, theirs)| (ours, theirs.join(" ")))
                .collect();
            said.sort_by(|a, b| daudio_core::circuit::natural_order(a.0, b.0));
            let lines: Vec<String> = said
                .chunks(8)
                .map(|row| {
                    row.iter()
                        .map(|(ours, theirs)| format!("{theirs} = {ours}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .collect();
            section("called here", &lines);
        }
        if let Some(kept) = &self.kept {
            let _ = writeln!(text, "the file is kept as {kept}");
        }
        if self.dry {
            text.push_str("nothing was made\n");
        } else if self.problems.is_empty() {
            text.push_str("no problems; look at it with `daudio circuit lint` and a picture\n");
        } else {
            for problem in &self.problems {
                let _ = writeln!(text, "problem: {problem}");
            }
        }
        text
    }
}

/// The kinds said as `MODEL=KIND`.
pub(crate) fn kinds_of(said: &[String]) -> Result<BTreeMap<String, String>, Failure> {
    said.iter()
        .map(|one| {
            one.split_once('=')
                .map(|(model, kind)| (model.trim().to_owned(), kind.trim().to_owned()))
                .filter(|(model, kind)| !model.is_empty() && !kind.is_empty())
                .ok_or_else(|| {
                    format!("`{one}` does not say a model's kind: write it as TL072=opamp").into()
                })
        })
        .collect()
}

/// The bytes of a file that is read whole, if it is no longer than a
/// file of its kind is read.
fn bytes_of(file: &Path) -> Result<Vec<u8>, Failure> {
    let size = std::fs::metadata(file)
        .map_err(|error| format!("{}: {error}", file.display()))?
        .len();
    if size > spice::LONGEST as u64 {
        return Err(format!(
            "{} is {size} bytes, and a file is read up to {}",
            file.display(),
            spice::LONGEST
        )
        .into());
    }
    Ok(std::fs::read(file).map_err(|error| format!("{}: {error}", file.display()))?)
}

/// Reads a file and makes its circuit in a project that has none.
pub(crate) async fn file(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    file: &Path,
    form: &Form<'_>,
    asked: &Asked,
    source: Option<&str>,
    dry: bool,
) -> Result<Imported, Failure> {
    let text = match form {
        Form::Kicad => String::from_utf8(bytes_of(file)?)
            .map_err(|_| format!("{} is not text: a schematic is", file.display()))?,
        Form::Spice => models::file_text(file)?.0,
        Form::Ltspice { .. } => ltspice::text_of(&bytes_of(file)?),
    };
    let called = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (_, project, circuit) = circuit::on_disk(projects, chosen).await?;
    if !circuit.components.is_empty() {
        return Err(format!(
            "`{project}` already has a circuit of {} components: a file is brought into a \
             project that has none (`daudio projects new NAME`)",
            circuit.components.len()
        )
        .into());
    }
    if let Some(address) = source
        && !daudio_core::parts::is_address(address)
    {
        return Err(format!(
            "`{address}` is not an address: where a file came from begins https:// and has no \
             spaces"
        )
        .into());
    }
    let library = models::library(projects)?;
    let mut asked = asked.clone();
    // A schematic has no title, and a netlist may have none: the file's
    // name is the circuit's then.
    let untitled = match form {
        Form::Spice => text
            .lines()
            .next()
            .is_none_or(|line| line.trim().is_empty()),
        Form::Kicad | Form::Ltspice { .. } => true,
    };
    if asked.name.is_none() && untitled {
        asked.name = file
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned());
    }
    let mut ordered = Vec::new();
    let mut sheet_files: Vec<PathBuf> = Vec::new();
    let read = match form {
        Form::Kicad => {
            // The sheets inside it are files beside it, named by it: each
            // is read from there and from nowhere else.
            let beside = file.parent().unwrap_or(Path::new("."));
            let mut sheets = kicad::Sheets::default();
            let mut waiting = kicad::sheets_of(&text)?;
            let mut seen: Vec<String> = Vec::new();
            while let Some(name) = waiting.pop() {
                if seen.contains(&name) {
                    continue;
                }
                seen.push(name.clone());
                let inside = Path::new(&name);
                let plain = inside
                    .components()
                    .all(|piece| matches!(piece, std::path::Component::Normal(_)));
                let path = beside.join(inside);
                if !plain || !path.is_file() {
                    // Said by the reader, as a sheet that was not given.
                    continue;
                }
                let inner = String::from_utf8(bytes_of(&path)?)
                    .map_err(|_| format!("{} is not text: a schematic is", path.display()))?;
                waiting.extend(kicad::sheets_of(&inner)?);
                sheets.add(&name, inner);
                sheet_files.push(path);
            }
            let (read, found) = kicad::read(
                &text,
                asked.name.as_deref().unwrap_or("schematic"),
                &sheets,
                &library,
                &asked,
            )?;
            ordered = found;
            read
        }
        Form::Spice => spice::read(&text, &library, &asked)?,
        Form::Ltspice { symbols } => {
            let mut given = ltspice::Symbols::default();
            for symbol in *symbols {
                let name = symbol
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default();
                given.add(&name, &ltspice::text_of(&bytes_of(symbol)?))?;
            }
            ltspice::read(&text, &given, &library, &asked)?
        }
    };
    let mut imported = Imported {
        project: project.clone(),
        file: called.clone(),
        read,
        dry,
        models: Vec::new(),
        parts: Vec::new(),
        sheets: sheet_files,
        kept: None,
        problems: Vec::new(),
    };
    if dry {
        imported.parts = ordered
            .iter()
            .map(|one| format!("{} is {} {}", one.reference, one.manufacturer, one.number))
            .collect();
        return Ok(imported);
    }

    // The models the file defines, by kind: the library runs each before
    // it takes it, and one it does not take is said and left to be found.
    let from = source.map_or_else(|| format!("the file {called}"), str::to_owned);
    let mut by_kind: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for model in &imported.read.models {
        by_kind
            .entry(&model.kind)
            .or_default()
            .push(model.name.clone());
    }
    for (kind, names) in by_kind {
        let import = Import {
            text: imported.read.definitions.clone(),
            names: names.clone(),
            kind: Some(kind.to_owned()),
            source: from.clone(),
            note: format!("Defined in a file that was brought in as {project}."),
            ..Import::default()
        };
        match models::import(projects, &import).await {
            Ok(done) => imported
                .models
                .extend(done.checks.into_iter().chain(done.notes)),
            Err(error) => imported.models.push(format!(
                "{} {} not brought into the library: {error}",
                names.join(", "),
                if names.len() == 1 { "was" } else { "were" }
            )),
        }
    }

    // Where it came from goes into the circuit itself: a file is what
    // its source gives, so nothing of it is unverified.
    let mut ops = imported.read.ops.clone();
    ops.push(CircuitOp::Origin {
        source: source.map_or_else(|| called.clone(), str::to_owned),
        how: "file".to_owned(),
    });
    let made = circuit::change(projects, Some(&project), &ops, false).await?;
    imported.problems = made["problems"]
        .as_array()
        .into_iter()
        .flatten()
        .map(
            |problem| match (problem["at"].as_str(), problem["message"].as_str()) {
                (Some(at), Some(message)) => format!("{at}: {message}"),
                _ => problem.to_string(),
            },
        )
        .collect();

    // The parts the file names by their makers' numbers: each goes into
    // the catalogue, and the component is that part. One the catalogue
    // has already is used as it is.
    let mut chosen: Vec<CircuitOp> = Vec::new();
    for one in &ordered {
        let known = parts::shown(projects, &one.number).is_ok();
        let record = daudio_core::parts::Part {
            id: one.number.clone(),
            kind: one.kind.clone(),
            manufacturer: one.manufacturer.clone(),
            number: one.number.clone(),
            datasheet: Some(one.datasheet.clone())
                .filter(|address| daudio_core::parts::is_address(address))
                .unwrap_or_default(),
            source: from.clone(),
            ..daudio_core::parts::Part::default()
        };
        let said = if known {
            Ok(format!(
                "{} is {}, which the catalogue has",
                one.reference, one.number
            ))
        } else {
            parts::add(projects, &record)
                .await
                .map(|added| format!("{} is {}, added to the catalogue", one.reference, added.id))
        };
        match said {
            Ok(said) => {
                imported.parts.push(said);
                chosen.push(CircuitOp::Set {
                    reference: one.reference.clone(),
                    field: Field::Part,
                    value: Some(one.number.clone()),
                });
            }
            Err(error) => imported.parts.push(format!(
                "{} is {} {}, which was not added to the catalogue: {error}",
                one.reference, one.manufacturer, one.number
            )),
        }
    }
    if !chosen.is_empty()
        && let Err(error) = circuit::change(projects, Some(&project), &chosen, false).await
    {
        imported.problems.push(format!(
            "the parts were not set on their components: {error}"
        ));
    }

    let new = New {
        address: source.map_or_else(|| format!("file:{called}"), str::to_owned),
        what: What::Schematic,
        title: imported.read.name.clone(),
        taken: match form {
            Form::Kicad => "the circuit, read from this schematic",
            Form::Spice => "the circuit, read from this netlist",
            Form::Ltspice { .. } => "the circuit, read from this schematic",
        }
        .to_owned(),
        part: None,
        fetched: None,
        file: Some(std::path::absolute(file)?),
    };
    match refs::add(projects, Some(&project), &new).await {
        Ok((_, added)) => {
            imported.kept = Some(if added.reference.file.is_empty() {
                format!(
                    "the reference {} (its address and hash only)",
                    added.reference.id
                )
            } else {
                format!("refs/{}", added.reference.file)
            });
        }
        Err(error) => imported
            .problems
            .push(format!("the file was not kept as a reference: {error}")),
    }
    // The sheets that were read with it are kept beside it.
    for sheet in imported.sheets.clone() {
        let name = sheet
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let new = New {
            address: format!("file:{name}"),
            what: What::Schematic,
            title: format!("{}: the sheet {name}", imported.read.name),
            taken: "a sheet of the circuit".to_owned(),
            part: None,
            fetched: None,
            file: Some(std::path::absolute(&sheet)?),
        };
        if let Err(error) = refs::add(projects, Some(&project), &new).await {
            imported.problems.push(format!(
                "the sheet {name} was not kept as a reference: {error}"
            ));
        }
    }
    Ok(imported)
}

pub async fn run(
    command: ImportCommand,
    chosen: Option<ProjectPath>,
    as_json: bool,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    let mut kicad = false;
    let (path, symbols, asked, source, dry_run) = match command {
        ImportCommand::Kicad {
            file,
            input,
            output,
            ground,
            kinds,
            name,
            source,
            dry_run,
        } => {
            kicad = true;
            let asked = Asked {
                name,
                input,
                output,
                ground,
                kinds: kinds_of(&kinds)?,
            };
            (file, None, asked, source, dry_run)
        }
        ImportCommand::Spice {
            file,
            input,
            output,
            kinds,
            name,
            source,
            dry_run,
        } => {
            let asked = Asked {
                name,
                input,
                output,
                ground: None,
                kinds: kinds_of(&kinds)?,
            };
            (file, None, asked, source, dry_run)
        }
        ImportCommand::Ltspice {
            file,
            symbols,
            input,
            output,
            kinds,
            name,
            source,
            dry_run,
        } => {
            let asked = Asked {
                name,
                input,
                output,
                ground: None,
                kinds: kinds_of(&kinds)?,
            };
            (file, Some(symbols), asked, source, dry_run)
        }
    };
    let form = match &symbols {
        None if kicad => Form::Kicad,
        None => Form::Spice,
        Some(symbols) => Form::Ltspice { symbols },
    };
    let imported = file(
        &projects,
        chosen.as_ref(),
        &path,
        &form,
        &asked,
        source.as_deref(),
        dry_run,
    )
    .await?;
    if as_json {
        println!("{:#}", imported.json());
    } else {
        print!("{}", imported.text());
    }
    Ok(if imported.problems.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
