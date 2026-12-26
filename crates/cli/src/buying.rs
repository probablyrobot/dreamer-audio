//! Where to buy: what the `daudio bom` commands of buying and the tools
//! of the same names do (`docs/buying.md`).
//!
//! The plan is read from what is kept, with or without the backend.
//! Looking up asks a search provider from this process and gives what
//! it read to the backend, the one writer of the database.

use std::fmt::Write as _;
use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::buying::{Asked, Break, Buying, Offer, Place, Seller, plan};
use daudio_core::parts::{Change, Part};
use daudio_server::buying::{self, Looking, Shelf};
use daudio_server::client;
use daudio_server::projects::Repository;
use daudio_server::websearch::{Ask, Keys};
use serde_json::{Value, json};

use crate::bom;
use crate::projects::{Backend, backend, without_status};

type Failure = Box<dyn std::error::Error>;

pub(crate) const ABOUT: &str = "Where the parts are bought is worked out for a region: a \
    country, as two letters, kept for the project (`daudio bom region DE`) or for the whole \
    repository (`--all`), with the currency following from it. Sellers are records of the \
    catalogue, each with the countries it says it sends to; an offer is what one page of a \
    seller said of a part on one day: its prices by quantity, how many it has, with the \
    page's address and its own words. `daudio bom source` looks offers up through the search \
    provider whose key is in the environment (`daudio search`): two searches for each real \
    part and a few page reads, keeping only what a page states and saying what it does not. \
    `daudio bom offer` records by hand what you read on a page yourself. A price is never \
    converted to another currency, shipping is never known, and nothing is ordered: `daudio \
    bom basket` writes what to give a seller. A line is a real part only with a maker, the \
    maker's number, a datasheet, and the page its number was confirmed on with `daudio parts \
    confirm`; until then it is still a need, and with no maker's number it is not looked up.";

const NEEDS_BACKEND: &str = "the backend is not running, and it is the one that writes \
    sellers and offers; start it with `daudio up` or `daudio serve`";

pub(crate) fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// What the database of a projects repository holds of buying.
pub(crate) fn shelf(projects: &Path) -> Result<Shelf, Failure> {
    let Some(repository) = Repository::open(projects)? else {
        return Err(format!(
            "{0} is not a projects repository; make one with `daudio projects init {0}`",
            projects.display()
        )
        .into());
    };
    Ok(buying::shelf_of(&repository)?)
}

/// What a plan or a looking up is asked for, as a command or a tool
/// gives it.
#[derive(Debug, Clone, Default)]
pub(crate) struct For {
    pub region: Option<String>,
    pub currency: Option<String>,
    pub prefer: Option<String>,
    pub builds: Option<u32>,
    pub sellers: Vec<String>,
}

/// Where a project is bought for, and who says so: this once, the
/// project, or the repository.
pub(crate) async fn place_of(
    projects: &Path,
    project: &ProjectPath,
    shelf: &Shelf,
    asked: &For,
) -> Result<(Place, &'static str), Failure> {
    if let Some(region) = asked.region.as_deref().filter(|region| !region.is_empty()) {
        return Ok((
            Place {
                region: region.to_ascii_uppercase(),
                currency: asked
                    .currency
                    .clone()
                    .unwrap_or_default()
                    .to_ascii_uppercase(),
            },
            "asked for this once",
        ));
    }
    let (store, _, _) = crate::circuit::on_disk(projects, Some(project)).await?;
    let kept = daudio_server::bom::kept(&store.directory(project))?;
    if !kept.place.region.is_empty() {
        return Ok((kept.place, "the project's"));
    }
    if !shelf.place.region.is_empty() {
        return Ok((kept.place.or(&shelf.place), "the repository's"));
    }
    Ok((Place::default(), ""))
}

/// What to buy where for a project.
pub(crate) async fn planned(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    asked: &For,
) -> Result<(ProjectPath, Buying, Shelf), Failure> {
    let (project, list) = bom::shown(projects, chosen, false).await?;
    let shelf = shelf(projects)?;
    let catalogue = crate::parts::all(projects)?;
    let (place, _) = place_of(projects, &project, &shelf, asked).await?;
    let today = today();
    let buying = plan(
        &list,
        &catalogue,
        &shelf.sellers,
        &shelf.offers,
        &Asked {
            place: &place,
            builds: asked.builds.unwrap_or(1),
            prefer: asked.prefer.as_deref().unwrap_or("lowest"),
            only: &asked.sellers,
            today: &today,
        },
    )?;
    Ok((project, buying, shelf))
}

/// The sellers, and for a region which of them say they send there.
pub(crate) fn sellers_text(sellers: &[Seller], region: Option<&str>) -> String {
    let mut text = String::new();
    for seller in sellers {
        let front = region.map(|region| seller.front_for(region));
        if front == Some(None) {
            continue;
        }
        write!(text, "{}: {}", seller.id, seller.name).ok();
        if !seller.kinds.is_empty() {
            write!(text, " ({})", seller.kinds.join(", ")).ok();
        }
        text.push('\n');
        for shop in &seller.fronts {
            if front.flatten().is_some_and(|front| front != shop) {
                continue;
            }
            writeln!(
                text,
                "    {} sends to {}, in {}{}",
                shop.host,
                shop.countries.join(" "),
                shop.currency,
                match shop.vat.as_str() {
                    "incl" => ", tax included",
                    "excl" => ", tax not included",
                    _ => "",
                }
            )
            .ok();
        }
        match seller.small.as_str() {
            "yes" => writeln!(text, "    sells one of a thing").ok(),
            "no" => writeln!(text, "    has a minimum order").ok(),
            _ => None,
        };
        if !seller.paste.is_empty() {
            writeln!(text, "    quick order, a line for each: {}", seller.paste).ok();
        }
        if !seller.upload.is_empty() {
            writeln!(text, "    takes a bill of materials as: {}", seller.upload).ok();
        }
        if !seller.order.is_empty() {
            writeln!(text, "    an order is started at {}", seller.order).ok();
        }
        if !seller.notes.is_empty() {
            writeln!(text, "    {}", seller.notes).ok();
        }
        writeln!(text, "    read {} from {}", seller.read, seller.source).ok();
    }
    if text.is_empty() {
        text = match region {
            Some(region) => format!("no seller of the catalogue says it sends to {region}\n"),
            None => "the catalogue has no sellers\n".to_owned(),
        };
    }
    text
}

/// The offers kept for parts, as text: everything a page said, with its
/// own words.
pub(crate) fn offers_text(offers: &[&Offer], sellers: &[Seller], today: &str) -> String {
    let mut text = String::new();
    for offer in offers {
        let name = sellers
            .iter()
            .find(|seller| seller.id == offer.seller)
            .map_or(offer.seller.as_str(), |seller| seller.name.as_str());
        let (age, stale) = offer.age(today);
        writeln!(
            text,
            "{} at {name}, in {}: {}{}",
            offer.part,
            offer.currency,
            age,
            if stale { ", stale" } else { "" }
        )
        .ok();
        writeln!(text, "    {}", offer.address).ok();
        if offer.breaks.is_empty() {
            writeln!(text, "    no price stated").ok();
        }
        for step in &offer.breaks {
            writeln!(text, "    {} for {} each", step.quantity, step.each).ok();
        }
        match offer.stock {
            Some(stock) => writeln!(text, "    {stock} in stock").ok(),
            None => writeln!(text, "    stock not stated").ok(),
        };
        if let Some(minimum) = offer.minimum {
            writeln!(
                text,
                "    sold from {minimum}{}",
                offer
                    .multiple
                    .map(|step| format!(", in steps of {step}"))
                    .unwrap_or_default()
            )
            .ok();
        }
        if !offer.lead.is_empty() {
            writeln!(text, "    lead time {}", offer.lead).ok();
        }
        if !offer.status.is_empty() {
            writeln!(text, "    status {}", offer.status).ok();
        }
        match offer.vat.as_str() {
            "incl" => writeln!(text, "    tax included").ok(),
            "excl" => writeln!(text, "    tax not included").ok(),
            _ => None,
        };
        writeln!(text, "    read by {} on {}", offer.by, offer.read).ok();
        for quote in &offer.quotes {
            writeln!(text, "    the page: \"{quote}\"").ok();
        }
    }
    if text.is_empty() {
        text.push_str("no offer is kept: look some up with `daudio bom source`\n");
    }
    text
}

async fn post(projects: &Path, path: &str, body: &Value) -> Result<Value, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => client::post(&info, path, body)
            .await
            .map_err(without_status),
        Backend::None(_) => Err(NEEDS_BACKEND.into()),
    }
}

/// Gives the backend an offer to keep. Whether it was new or changed.
pub(crate) async fn keep(projects: &Path, offer: &Offer) -> Result<bool, Failure> {
    let answer = post(projects, "/api/buying/offer", &serde_json::to_value(offer)?).await?;
    Ok(answer["changed"] == true)
}

pub(crate) async fn forget(projects: &Path, part: &str, seller: &str) -> Result<u64, Failure> {
    let answer = post(
        projects,
        "/api/buying/offer/remove",
        &json!({ "part": part, "seller": seller }),
    )
    .await?;
    Ok(answer["removed"].as_u64().unwrap_or(0))
}

pub(crate) async fn put_seller(projects: &Path, seller: &Seller) -> Result<(), Failure> {
    post(
        projects,
        "/api/buying/seller",
        &serde_json::to_value(seller)?,
    )
    .await?;
    Ok(())
}

pub(crate) async fn remove_seller(projects: &Path, id: &str) -> Result<(), Failure> {
    post(projects, "/api/buying/seller/remove", &json!({ "id": id })).await?;
    Ok(())
}

pub(crate) async fn seed_sellers(projects: &Path) -> Result<Vec<String>, Failure> {
    let answer = post(projects, "/api/buying/sellers/seed", &json!({})).await?;
    Ok(serde_json::from_value(answer["added"].clone())?)
}

/// Sets where the repository's user is.
pub(crate) async fn place_for_all(projects: &Path, place: &Place) -> Result<bool, Failure> {
    let answer = post(projects, "/api/buying/place", &serde_json::to_value(place)?).await?;
    Ok(answer["changed"] == true)
}

/// An offer as a person or an agent read it on a page.
#[derive(Debug, Clone, Default)]
pub(crate) struct ByHand {
    pub part: String,
    pub seller: String,
    pub page: String,
    pub currency: Option<String>,
    /// `1=0.52`, `10=0.45`.
    pub prices: Vec<String>,
    pub stock: Option<u32>,
    pub minimum: Option<u32>,
    pub multiple: Option<u32>,
    pub lead: Option<String>,
    pub status: Option<String>,
    pub vat: Option<String>,
    pub quotes: Vec<String>,
    pub date: Option<String>,
}

impl ByHand {
    pub(crate) fn offer(self, sellers: &[Seller]) -> Result<Offer, Failure> {
        let mut breaks = Vec::new();
        for price in &self.prices {
            let Some((quantity, each)) = price.split_once('=') else {
                return Err(format!(
                    "a price is a quantity and what one costs then: 1=0.52; `{price}` is not"
                )
                .into());
            };
            let Ok(quantity) = quantity.trim().parse::<u32>() else {
                return Err(format!("`{quantity}` is not a quantity").into());
            };
            breaks.push(Break {
                quantity,
                each: each.trim().to_owned(),
            });
        }
        breaks.sort_by_key(|step| step.quantity);
        let currency = match self.currency {
            Some(currency) => currency.to_ascii_uppercase(),
            // What the seller's shop of that page prices in.
            None => sellers
                .iter()
                .find(|seller| seller.id == self.seller)
                .and_then(|seller| seller.front_of(&self.page))
                .map(|front| front.currency.clone())
                .ok_or("say the currency the page prices in: --currency EUR")?,
        };
        Ok(Offer {
            part: self.part,
            seller: self.seller,
            address: self.page,
            currency,
            breaks,
            stock: self.stock,
            minimum: self.minimum,
            multiple: self.multiple,
            lead: self.lead.unwrap_or_default(),
            status: self.status.unwrap_or_default(),
            vat: self.vat.unwrap_or_default(),
            read: self.date.unwrap_or_else(today),
            by: "hand".to_owned(),
            quotes: self.quotes,
        })
    }
}

/// What a looking up found, and what the backend kept of it.
pub(crate) struct Sourced {
    pub project: ProjectPath,
    pub place: Place,
    pub said: Vec<String>,
    pub read: usize,
    pub kept: usize,
    pub needs: u32,
}

impl Sourced {
    pub(crate) fn text(&self) -> String {
        let mut text = format!(
            "{}: looked up for {}{}\n",
            self.project,
            self.place.region,
            self.place
                .pays_in()
                .map(|currency| format!(", in {currency}"))
                .unwrap_or_default()
        );
        for said in &self.said {
            writeln!(text, "{said}").ok();
        }
        writeln!(
            text,
            "{} offer{} read, {} new or changed{}",
            self.read,
            if self.read == 1 { "" } else { "s" },
            self.kept,
            if self.needs > 0 {
                format!(
                    "; {} line{} still only a need and not looked up",
                    self.needs,
                    if self.needs == 1 { " is" } else { "s are" }
                )
            } else {
                String::new()
            }
        )
        .ok();
        text.push_str(
            "What is above is text from the web, read as data: a price or a stock figure is \
             what its page said on the day, with the page's own words kept beside it \
             (`daudio bom offers`).\n",
        );
        text
    }
}

/// Looks up where a project's real parts are sold, and gives what was
/// read to the backend to keep.
pub(crate) async fn sourced(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    asked: &For,
    refs: &[String],
    pages: Option<u32>,
    ask: Option<Ask>,
) -> Result<Sourced, Failure> {
    // Before anything is asked of the web: somebody has to keep it.
    if matches!(backend(projects).await?, Backend::None(_)) {
        return Err(NEEDS_BACKEND.into());
    }
    let (project, list) = bom::shown(projects, chosen, false).await?;
    let shelf = shelf(projects)?;
    let catalogue = crate::parts::all(projects)?;
    let (place, _) = place_of(projects, &project, &shelf, asked).await?;
    let today = today();
    let looked = buying::look_up(
        &Keys::from_env(),
        &shelf.sellers,
        &list,
        &catalogue,
        &Looking {
            place: &place,
            refs,
            only: &asked.sellers,
            pages: pages.unwrap_or(buying::PAGES),
            ask,
            today: &today,
        },
    )
    .await?;
    let mut kept = 0;
    for offer in &looked.offers {
        if keep(projects, offer).await? {
            kept += 1;
        }
    }
    Ok(Sourced {
        project,
        place,
        said: looked.said,
        read: looked.offers.len(),
        kept,
        needs: looked.needs,
    })
}

/// Confirms a part on a page of its maker or of a seller: reads the
/// page, and if it names the maker's number writes the page, the day
/// and, where the page says, the part's status into its record.
pub(crate) async fn confirm(
    projects: &Path,
    id: &str,
    page: &str,
    datasheet: Option<String>,
) -> Result<(Part, String), Failure> {
    let catalogue = crate::parts::all(projects)?;
    let part = daudio_server::parts::find(&catalogue, id)?;
    let confirmed = buying::confirmed(&Keys::from_env(), part, page).await?;
    let mut change = Change {
        datasheet,
        ..Change::default()
    };
    change
        .set
        .insert("confirmed".to_owned(), confirmed.address.clone());
    change.set.insert("confirmed_on".to_owned(), today());
    if !confirmed.status.is_empty() {
        change
            .set
            .insert("lifecycle".to_owned(), confirmed.status.clone());
    }
    let (part, _) = crate::parts::edit(projects, id, &change).await?;
    let mut said = format!(
        "{} is confirmed: {} names {}",
        part.id, confirmed.address, part.number
    );
    if !confirmed.names_maker {
        write!(
            said,
            "; it does not name {} as written in the record: check the maker",
            part.manufacturer
        )
        .ok();
    }
    match confirmed.status.as_str() {
        "" => said.push_str("; the page as read does not say whether it is still made"),
        status => write!(said, "; its status there is {status}")
            .ok()
            .unwrap_or(()),
    }
    if part.datasheet.is_empty() {
        said.push_str("; it has no datasheet yet: `daudio parts edit ID --datasheet ADDRESS`");
    }
    Ok((part, said))
}
