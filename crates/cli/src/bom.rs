//! `daudio bom`: the bill of materials of a project, derived from its
//! circuit, the parts catalogue and a run at rest; and the little a
//! project keeps for it.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use daudio_core::ProjectPath;
use daudio_core::bom::{Bom, BomOp, Extra, Price};
use daudio_server::bom;
use daudio_server::parts;
use serde_json::json;

use crate::circuit;
use crate::sim::{self, Which};

type Failure = Box<dyn std::error::Error>;

/// What the list is and how it is read, for the command's help and the
/// tools'.
pub(crate) const ABOUT: &str = "The bill of materials is what to buy to build the circuit. It \
    is derived each time, never kept: a line for each thing to buy, with the components it is \
    for. Components are one line when they are the same part, or, with no part chosen, the \
    same kind and value asking the same of a part; the sections of a device (V1a, V1b) are one \
    device. A component with a `part` that the catalogue has is that part; one without is \
    described by what the circuit needs (\"any 4.7k resistor, 1%, 0.25 W or more\") with parts \
    of the catalogue that would do. The circuit is run at rest, and what each part sees \
    (voltage across capacitors and transistors, power in resistors, transistors and tubes, an \
    op-amp's supply) is held against the chosen part's rating: `under-rated` when it sees more \
    than it is rated for, `little margin` when it is rated for less than 1.25 times the \
    voltage or twice the power. Sources of the simulation are not parts. Choose a part with \
    `daudio circuit set REF part ID`. What a project keeps (bom.json): a note on a component, \
    that one is not fitted, a price for a line (an amount, a currency, a day and where it was \
    read), and extra lines for hardware that is in no schematic. Prices are a snapshot and \
    are summed by currency.";

#[derive(Args)]
pub struct Target {
    /// The project [default: the selected one]
    #[arg(long, global = true, value_name = "PATH")]
    project: Option<ProjectPath>,
    /// Print the answer as JSON.
    #[arg(long, global = true)]
    json: bool,
}

/// A price as the command line gives one.
#[derive(Args)]
pub struct PriceOf {
    /// What one costs: 0.12
    #[arg(value_name = "EACH")]
    each: Option<String>,
    /// EUR, USD, GBP.
    #[arg(long)]
    currency: Option<String>,
    /// Where it was read: a shop's page, an invoice.
    #[arg(long)]
    source: Option<String>,
    /// The day it was read, if not today: 2027-01-31
    #[arg(long, value_name = "DAY")]
    date: Option<String>,
}

impl PriceOf {
    fn price(self) -> Result<Option<Price>, Failure> {
        let Some(each) = self.each else {
            if self.currency.is_some() || self.source.is_some() || self.date.is_some() {
                return Err(
                    "say what one costs: `daudio bom price R1 0.12 --currency EUR \
                            --source ...`"
                        .into(),
                );
            }
            return Ok(None);
        };
        let (Some(currency), Some(source)) = (self.currency, self.source) else {
            return Err("a price has a --currency and a --source: where it was read".into());
        };
        Ok(Some(Price {
            each,
            currency,
            date: self.date.unwrap_or_else(today),
            source,
        }))
    }
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[derive(Subcommand)]
pub enum BomCommand {
    /// Print the list. This is what `daudio bom` alone does.
    #[command(after_help = ABOUT)]
    Show {
        /// Do not run the circuit: ratings are then not checked.
        #[arg(long)]
        no_run: bool,
    },
    /// Put a note on components; an empty one takes it away.
    Note {
        text: String,
        #[arg(required = true, value_name = "REF")]
        refs: Vec<String>,
    },
    /// Say that components are to be fitted, or with --no that they are
    /// not: they stay in the list, cost nothing and are not counted.
    Fit {
        #[arg(required = true, value_name = "REF")]
        refs: Vec<String>,
        /// Not fitted.
        #[arg(long)]
        no: bool,
    },
    /// Give the line a component is in its price, or with no amount take
    /// it away. Lines with no part chosen that are the same kind and
    /// value share one.
    Price {
        #[arg(value_name = "REF")]
        reference: String,
        #[command(flatten)]
        price: PriceOf,
    },
    /// Add a line for something that is in no schematic, or change the
    /// one of that name: an enclosure, knobs, sockets.
    Extra {
        /// A name to change or remove it by: enclosure, knob.
        id: String,
        /// What it is: "1590B die-cast enclosure".
        #[arg(long)]
        description: String,
        #[arg(long, default_value_t = 1)]
        quantity: u32,
        #[arg(long)]
        note: Option<String>,
        /// What one costs: 7.90
        #[arg(long, value_name = "EACH", requires_all = ["currency", "source"])]
        price: Option<String>,
        #[arg(long, requires = "price")]
        currency: Option<String>,
        /// Where the price was read.
        #[arg(long, requires = "price")]
        source: Option<String>,
        /// The day it was read, if not today.
        #[arg(long, value_name = "DAY", requires = "price")]
        date: Option<String>,
    },
    /// Take an extra line out.
    RemoveExtra { id: String },
    /// Write the list out: as a CSV file for a spreadsheet or a shop's
    /// upload, or as a text table for the project's notes.
    Export {
        #[arg(long, value_enum, default_value_t = Format::Csv)]
        format: Format,
        /// The file to write [default: print it]
        #[arg(long, value_name = "FILE")]
        to: Option<PathBuf>,
        /// Do not run the circuit: ratings are then not checked.
        #[arg(long)]
        no_run: bool,
    },
}

/// What a list is written out as.
#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    /// A row for each line, with a header.
    Csv,
    /// A table of text, with what it comes to under it.
    Table,
}

impl Format {
    pub(crate) fn of(self, list: &Bom) -> String {
        match self {
            Self::Csv => list.csv(),
            Self::Table => list.table(),
        }
    }
}

/// The project's bill of materials. The circuit is run at rest unless
/// `run` is false: in the backend if it is running, so that the window
/// shows what was found, or here.
pub(crate) async fn shown(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    run: bool,
) -> Result<(ProjectPath, Bom), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let directory = store.directory(&project);
    let point = if run {
        match sim::analysed(projects, Some(&project), Which::Named("op".to_owned())).await {
            Ok(report) => report
                .at_rest()
                .ok_or_else(|| "the analysis `op` did not give the circuit at rest".to_owned()),
            Err(error) => Err(error.to_string()),
        }
    } else {
        Err(String::new())
    };
    let mut list = bom::of(&directory, &circuit, &catalogue, point.as_ref().ok())?;
    if let Err(why) = &point
        && !why.is_empty()
    {
        bom::unmeasured(&mut list, why);
    }
    Ok((project, list))
}

/// Changes what the project keeps, all or none. What each change did.
pub(crate) async fn edit(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    ops: &[BomOp],
) -> Result<(ProjectPath, Vec<String>), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let said = bom::edit(&store.directory(&project), &circuit, &catalogue, ops)?;
    Ok((project, said))
}

pub async fn run(
    command: Option<BomCommand>,
    target: Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    let chosen = target.project.as_ref();
    let op = match command.unwrap_or(BomCommand::Show { no_run: false }) {
        BomCommand::Show { no_run } => {
            let (project, list) = shown(&projects, chosen, !no_run).await?;
            if target.json {
                println!("{:#}", json!({ "project": project, "bom": list }));
            } else {
                print!("{project}:\n{}", list.text());
            }
            return Ok(ExitCode::SUCCESS);
        }
        BomCommand::Export { format, to, no_run } => {
            let (project, list) = shown(&projects, chosen, !no_run).await?;
            let text = format.of(&list);
            match to {
                Some(file) => {
                    std::fs::write(&file, &text)
                        .map_err(|error| format!("{}: {error}", file.display()))?;
                    println!(
                        "{project}: wrote {} line{} to {}",
                        list.lines.len() + list.extras.len(),
                        if list.lines.len() + list.extras.len() == 1 {
                            ""
                        } else {
                            "s"
                        },
                        file.display()
                    );
                }
                None => print!("{text}"),
            }
            return Ok(ExitCode::SUCCESS);
        }
        BomCommand::Note { text, refs } => BomOp::Note { refs, note: text },
        BomCommand::Fit { refs, no } => BomOp::Fit { refs, fit: !no },
        BomCommand::Price { reference, price } => BomOp::Price {
            reference,
            price: price.price()?,
        },
        BomCommand::Extra {
            id,
            description,
            quantity,
            note,
            price,
            currency,
            source,
            date,
        } => BomOp::Extra(Extra {
            id,
            description,
            quantity,
            note: note.unwrap_or_default(),
            price: price.map(|each| Price {
                each,
                currency: currency.unwrap_or_default(),
                date: date.unwrap_or_else(today),
                source: source.unwrap_or_default(),
            }),
        }),
        BomCommand::RemoveExtra { id } => BomOp::RemoveExtra { id },
    };
    let (project, said) = edit(&projects, chosen, &[op]).await?;
    if target.json {
        println!("{:#}", json!({ "project": project, "result": said }));
    } else {
        println!("{project}: {}", said.join("; "));
    }
    Ok(ExitCode::SUCCESS)
}
