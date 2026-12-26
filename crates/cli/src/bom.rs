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

use crate::buying::{self, ByHand, For};
use crate::circuit;
use crate::search::ask_named;
use crate::sim::{self, Which};
use daudio_server::websearch::Ask;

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
    /// Where this project's parts are bought for: a country as two
    /// letters. Without one, say where that is now.
    #[command(after_help = buying::ABOUT)]
    Region {
        #[arg(value_name = "CC")]
        region: Option<String>,
        /// The currency, where it is not the country's.
        #[arg(long, requires = "region")]
        currency: Option<String>,
        /// For every project of the repository that says nothing of its
        /// own. Needs the backend.
        #[arg(long)]
        all: bool,
        /// Say nothing any more: the project follows the repository,
        /// or with --all the repository says nothing.
        #[arg(long, conflicts_with = "region")]
        none: bool,
    },
    /// The sellers of the catalogue; with --region, those that say
    /// they send there. With --seed, give the catalogue the sellers
    /// this build comes with and it has not (needs the backend).
    Sellers {
        #[arg(long, value_name = "CC")]
        region: Option<String>,
        #[arg(long)]
        seed: bool,
    },
    /// Add a seller from a file of its record as JSON (docs/buying.md),
    /// or write over the one of its id; --remove takes one out with
    /// its offers. Needs the backend.
    Seller {
        #[arg(value_name = "FILE", required_unless_present = "remove")]
        file: Option<PathBuf>,
        #[arg(long, value_name = "ID")]
        remove: Option<String>,
    },
    /// Look up where the bill's real parts are sold in the region,
    /// through the search provider, and keep what the pages state.
    /// Needs a provider's key and the backend.
    #[command(after_help = buying::ABOUT)]
    Source {
        #[command(flatten)]
        wanted: BuyFor,
        /// Only the line of this component. May be given more than once.
        #[arg(long = "line", value_name = "REF")]
        lines: Vec<String>,
        /// How many of a part's pages are read at most, from 1 to 4.
        #[arg(long, value_name = "N")]
        pages: Option<u32>,
        /// `parallel`, `exa` or `both`.
        #[arg(long, value_parser = ask_named)]
        provider: Option<Ask>,
    },
    /// The offers kept for the bill's parts, in every region, with the
    /// words of the pages they were read from.
    Offers {
        /// Only of these components' parts.
        #[arg(value_name = "REF")]
        refs: Vec<String>,
    },
    /// Record what you read on a seller's page of a part yourself, or
    /// forget what a seller offered it for. Needs the backend.
    Offer {
        /// The part, by its id in the catalogue.
        part: String,
        #[arg(long, value_name = "ID")]
        seller: String,
        /// The page it was read on.
        #[arg(long, value_name = "ADDRESS", required_unless_present = "forget")]
        page: Option<String>,
        /// What the page prices in; the seller's shop's without it.
        #[arg(long)]
        currency: Option<String>,
        /// A quantity and what one costs then: 1=0.52. May be given
        /// more than once.
        #[arg(long = "price", value_name = "N=EACH")]
        prices: Vec<String>,
        #[arg(long)]
        stock: Option<u32>,
        #[arg(long)]
        minimum: Option<u32>,
        #[arg(long)]
        multiple: Option<u32>,
        /// How long it takes when there is none, as said: "26 Weeks".
        #[arg(long)]
        lead: Option<String>,
        /// active, nrnd, last_buy or obsolete, where the page said.
        #[arg(long)]
        status: Option<String>,
        /// incl or excl: whether the tax is in, where the page said.
        #[arg(long)]
        vat: Option<String>,
        /// A line of the page a figure was read from. May be given more
        /// than once.
        #[arg(long = "quote", value_name = "TEXT")]
        quotes: Vec<String>,
        /// The day it was read; today without it.
        #[arg(long, value_name = "DAY")]
        date: Option<String>,
        #[arg(long)]
        forget: bool,
    },
    /// What to buy where: for each line the offers of the sellers that
    /// send to the region and the one to take, with what each seller
    /// comes to.
    #[command(after_help = buying::ABOUT)]
    Buy {
        #[command(flatten)]
        wanted: BuyFor,
    },
    /// Write what is bought from one seller as the file to give to it:
    /// its quick order's lines where its form is known, else a table.
    /// Nothing is ordered.
    Basket {
        seller: String,
        /// The file; printed without it.
        #[arg(long, value_name = "FILE")]
        to: Option<PathBuf>,
        #[command(flatten)]
        wanted: BuyFor,
    },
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
/// What a plan is asked for.
#[derive(Args, Clone, Default)]
pub struct BuyFor {
    /// A country for this once, in place of the project's: DE, US.
    #[arg(long, value_name = "CC")]
    region: Option<String>,
    /// The currency, where it is not the country's.
    #[arg(long, requires = "region")]
    currency: Option<String>,
    /// `lowest`: each line where it costs least. `fewest`: from as few
    /// sellers as have it all.
    #[arg(long, value_name = "HOW")]
    prefer: Option<String>,
    /// How many are built: 1, 5, 10.
    #[arg(long, value_name = "N")]
    builds: Option<u32>,
    /// Only this seller. May be given more than once.
    #[arg(long = "seller", value_name = "ID")]
    sellers: Vec<String>,
}

impl BuyFor {
    fn asked(self) -> For {
        For {
            region: self.region,
            currency: self.currency,
            prefer: self.prefer,
            builds: self.builds,
            sellers: self.sellers,
        }
    }
}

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
        BomCommand::Region {
            region,
            currency,
            all,
            none,
        } => {
            let place = daudio_core::buying::Place {
                region: region.clone().unwrap_or_default().to_ascii_uppercase(),
                currency: currency.unwrap_or_default().to_ascii_uppercase(),
            };
            if all && (region.is_some() || none) {
                let changed = buying::place_for_all(&projects, &place).await?;
                if target.json {
                    println!("{:#}", json!({ "repository": place, "changed": changed }));
                } else if place.region.is_empty() {
                    println!("the repository says nothing of where its user is");
                } else {
                    println!(
                        "the repository is bought for {}{}",
                        place.region,
                        place
                            .pays_in()
                            .map(|currency| format!(", in {currency}"))
                            .unwrap_or_default()
                    );
                }
                return Ok(ExitCode::SUCCESS);
            }
            if region.is_none() && !none {
                let (store, project, _) = circuit::on_disk(&projects, chosen).await?;
                let kept = bom::kept(&store.directory(&project))?;
                let shelf = buying::shelf(&projects)?;
                let (place, from) =
                    buying::place_of(&projects, &project, &shelf, &For::default()).await?;
                if target.json {
                    println!(
                        "{:#}",
                        json!({
                            "project": project,
                            "region": place.region,
                            "currency": place.pays_in(),
                            "of_project": kept.place,
                            "of_repository": shelf.place,
                        })
                    );
                } else if place.region.is_empty() {
                    println!(
                        "{project}: nobody said where it is bought for; `daudio bom region DE` \
                         for this project, with --all for the repository"
                    );
                } else {
                    println!(
                        "{project}: bought for {}{} ({from})",
                        place.region,
                        place
                            .pays_in()
                            .map(|currency| format!(", in {currency}"))
                            .unwrap_or_default()
                    );
                }
                return Ok(ExitCode::SUCCESS);
            }
            BomOp::Region {
                region: place.region,
                currency: place.currency,
            }
        }
        BomCommand::Sellers { region, seed } => {
            if seed {
                let added = buying::seed_sellers(&projects).await?;
                if target.json {
                    println!("{:#}", json!({ "added": added }));
                } else if added.is_empty() {
                    println!("the catalogue has every seller this build comes with");
                } else {
                    println!("added {}", added.join(", "));
                }
                return Ok(ExitCode::SUCCESS);
            }
            let shelf = buying::shelf(&projects)?;
            let region = region.map(|region| region.to_ascii_uppercase());
            if target.json {
                let sellers: Vec<_> = shelf
                    .sellers
                    .iter()
                    .filter(|seller| {
                        region
                            .as_deref()
                            .is_none_or(|region| seller.front_for(region).is_some())
                    })
                    .collect();
                println!("{:#}", json!({ "sellers": sellers }));
            } else {
                print!(
                    "{}",
                    buying::sellers_text(&shelf.sellers, region.as_deref())
                );
            }
            return Ok(ExitCode::SUCCESS);
        }
        BomCommand::Seller { file, remove } => {
            if let Some(id) = remove {
                buying::remove_seller(&projects, &id).await?;
                println!("took out the seller {id} with its offers");
                return Ok(ExitCode::SUCCESS);
            }
            let file = file.expect("a file or --remove");
            let text = std::fs::read_to_string(&file)
                .map_err(|error| format!("{}: {error}", file.display()))?;
            let seller: daudio_core::buying::Seller = serde_json::from_str(&text)
                .map_err(|error| format!("{}: {error}", file.display()))?;
            buying::put_seller(&projects, &seller).await?;
            println!(
                "the catalogue has the seller {} ({})",
                seller.id, seller.name
            );
            return Ok(ExitCode::SUCCESS);
        }
        BomCommand::Source {
            wanted,
            lines,
            pages,
            provider,
        } => {
            let sourced =
                buying::sourced(&projects, chosen, &wanted.asked(), &lines, pages, provider)
                    .await?;
            if target.json {
                println!(
                    "{:#}",
                    json!({
                        "project": sourced.project,
                        "region": sourced.place.region,
                        "said": sourced.said,
                        "read": sourced.read,
                        "kept": sourced.kept,
                        "needs": sourced.needs,
                    })
                );
            } else {
                print!("{}", sourced.text());
            }
            return Ok(ExitCode::SUCCESS);
        }
        BomCommand::Offers { refs } => {
            let (project, list) = shown(&projects, chosen, false).await?;
            let shelf = buying::shelf(&projects)?;
            for reference in &refs {
                if !list.lines.iter().any(|line| line.refs.contains(reference)) {
                    return Err(format!("there is no {reference} in the bill of materials").into());
                }
            }
            let parts: Vec<&str> = list
                .lines
                .iter()
                .filter(|line| {
                    refs.is_empty() || line.refs.iter().any(|reference| refs.contains(reference))
                })
                .map(|line| line.part.as_str())
                .filter(|part| !part.is_empty())
                .collect();
            let offers: Vec<_> = shelf
                .offers
                .iter()
                .filter(|offer| {
                    parts
                        .iter()
                        .any(|part| part.eq_ignore_ascii_case(&offer.part))
                })
                .collect();
            if target.json {
                println!("{:#}", json!({ "project": project, "offers": offers }));
            } else {
                print!(
                    "{project}:\n{}",
                    buying::offers_text(&offers, &shelf.sellers, &buying::today())
                );
            }
            return Ok(ExitCode::SUCCESS);
        }
        BomCommand::Offer {
            part,
            seller,
            page,
            currency,
            prices,
            stock,
            minimum,
            multiple,
            lead,
            status,
            vat,
            quotes,
            date,
            forget,
        } => {
            if forget {
                let removed = buying::forget(&projects, &part, &seller).await?;
                println!(
                    "{}",
                    if removed == 0 {
                        format!("no offer of {part} at {seller} was kept")
                    } else {
                        format!("forgot what {seller} offered {part} for")
                    }
                );
                return Ok(ExitCode::SUCCESS);
            }
            let shelf = buying::shelf(&projects)?;
            let offer = ByHand {
                part,
                seller,
                page: page.expect("a page or --forget"),
                currency,
                prices,
                stock,
                minimum,
                multiple,
                lead,
                status,
                vat,
                quotes,
                date,
            }
            .offer(&shelf.sellers)?;
            let changed = buying::keep(&projects, &offer).await?;
            if target.json {
                println!("{:#}", json!({ "offer": offer, "changed": changed }));
            } else {
                println!(
                    "{} what {} offers {} for, as read on {}",
                    if changed { "kept" } else { "had already" },
                    offer.seller,
                    offer.part,
                    offer.read
                );
            }
            return Ok(ExitCode::SUCCESS);
        }
        BomCommand::Buy { wanted } => {
            let (project, plan, _) = buying::planned(&projects, chosen, &wanted.asked()).await?;
            if target.json {
                println!("{:#}", json!({ "project": project, "buying": plan }));
            } else {
                print!("{project}, {}", plan.text());
            }
            return Ok(ExitCode::SUCCESS);
        }
        BomCommand::Basket { seller, to, wanted } => {
            let (project, plan, shelf) =
                buying::planned(&projects, chosen, &wanted.asked()).await?;
            let Some(record) = shelf.sellers.iter().find(|record| record.id == seller) else {
                return Err(format!(
                    "there is no seller `{seller}`; `daudio bom sellers` lists them"
                )
                .into());
            };
            let (name, text) = plan.basket(record)?;
            match to {
                Some(file) => {
                    std::fs::write(&file, &text)
                        .map_err(|error| format!("{}: {error}", file.display()))?;
                    println!(
                        "{project}: wrote what is bought from {} to {}{}; nothing is ordered",
                        record.name,
                        file.display(),
                        if record.order.is_empty() {
                            String::new()
                        } else {
                            format!(", to give to it at {}", record.order)
                        }
                    );
                }
                None if target.json => {
                    println!(
                        "{:#}",
                        json!({ "project": project, "seller": seller, "name": name, "text": text })
                    );
                }
                None => print!("{text}"),
            }
            return Ok(ExitCode::SUCCESS);
        }
    };
    let (project, said) = edit(&projects, chosen, &[op]).await?;
    if target.json {
        println!("{:#}", json!({ "project": project, "result": said }));
    } else {
        println!("{project}: {}", said.join("; "));
    }
    Ok(ExitCode::SUCCESS)
}
