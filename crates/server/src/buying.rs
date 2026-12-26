//! Where to buy: the sellers and their offers as the database has them,
//! and looking offers up (`docs/buying.md`).
//!
//! The types, the reading of a page and the plan are
//! `daudio_core::buying`. Sellers and offers are rows of `bench.sqlite`,
//! written only here. Looking up asks a search provider through
//! `websearch`, in the process of the command that asked: the backend
//! and the pages still ask the network for nothing. Only what a page
//! states is kept, with its address, its day and its own words.

use std::fmt;

use daudio_core::bom::Bom;
use daudio_core::buying::{Offer, Place, Seller, read_page, seed};
use daudio_core::parts::Part;
use daudio_core::websearch::What;

use crate::db::Database;
use crate::projects::Repository;
use crate::websearch::{Ask, Keys, PAGE_CHARS, read, search};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuyError {
    Refused(String),
    Io(String),
}

impl BuyError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for BuyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(problem) | Self::Io(problem) => write!(f, "{problem}"),
        }
    }
}

impl std::error::Error for BuyError {}

fn io(error: &dyn fmt::Display) -> BuyError {
    BuyError::Io(format!(
        "the sellers and offers cannot be read or written: {error}"
    ))
}

/// What a database holds of buying. A record that does not pass its
/// checks is left out: its address would become a link.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shelf {
    pub sellers: Vec<Seller>,
    pub offers: Vec<Offer>,
    /// Where the repository says its user is.
    pub place: Place,
}

pub fn shelf(database: &Database) -> Result<Shelf, BuyError> {
    let mut sellers = database.sellers().map_err(|error| io(&error))?;
    sellers.retain(|seller| seller.problems().is_empty());
    let mut offers = database.offers().map_err(|error| io(&error))?;
    offers.retain(|offer| {
        offer.problems().is_empty()
            && sellers
                .iter()
                .find(|seller| seller.id == offer.seller)
                .is_some_and(|seller| seller.front_of(&offer.address).is_some())
    });
    let place = database.place().map_err(|error| io(&error))?;
    Ok(Shelf {
        sellers,
        offers,
        place: if place.problems().is_empty() {
            place
        } else {
            Place::default()
        },
    })
}

/// The same for a database nobody has open to write; one that is not
/// there yet has the sellers it will be made with.
pub fn shelf_of(repository: &Repository) -> Result<Shelf, BuyError> {
    let file = repository.database();
    if !file.exists() {
        return Ok(Shelf {
            sellers: seed(),
            ..Shelf::default()
        });
    }
    let database = Database::open_read_only(&file).map_err(|error| io(&error))?;
    shelf(&database)
}

/// Adds a seller, or writes over the one of its id.
pub fn put_seller(database: &mut Database, seller: &Seller) -> Result<(), BuyError> {
    if let Some(problem) = seller.problems().first() {
        return Err(BuyError::Refused(problem.clone()));
    }
    database.put_seller(seller).map_err(|error| io(&error))
}

pub fn remove_seller(database: &mut Database, id: &str) -> Result<(), BuyError> {
    if database.remove_seller(id).map_err(|error| io(&error))? {
        Ok(())
    } else {
        Err(BuyError::Refused(format!(
            "there is no seller `{}`",
            id.replace(|c: char| c.is_control(), " ")
        )))
    }
}

/// Gives the database the sellers this build comes with and it has not.
/// None that is there is changed. Only when somebody asks.
pub fn take_seed(database: &mut Database) -> Result<Vec<String>, BuyError> {
    let have = database.sellers().map_err(|error| io(&error))?;
    let mut added = Vec::new();
    for seller in seed() {
        if !have.iter().any(|had| had.id == seller.id) {
            database.put_seller(&seller).map_err(|error| io(&error))?;
            added.push(seller.id);
        }
    }
    Ok(added)
}

/// Keeps an offer: what a page said of a part. It is refused unless the
/// part and the seller are there and the page is on one of the seller's
/// hosts. Whether anything was written.
pub fn keep_offer(
    database: &mut Database,
    catalogue: &[Part],
    mut offer: Offer,
) -> Result<bool, BuyError> {
    let refused = |problem: String| BuyError::Refused(problem);
    if let Some(problem) = offer.problems().first() {
        return Err(refused(problem.clone()));
    }
    let Some(part) = catalogue
        .iter()
        .find(|part| part.id.eq_ignore_ascii_case(&offer.part))
    else {
        return Err(refused(format!(
            "the catalogue has no part {}: add it first with `daudio parts add`",
            offer.part
        )));
    };
    offer.part.clone_from(&part.id);
    let sellers = database.sellers().map_err(|error| io(&error))?;
    let Some(seller) = sellers.iter().find(|seller| seller.id == offer.seller) else {
        return Err(refused(format!(
            "there is no seller `{}`; `daudio bom sellers` lists them",
            offer.seller
        )));
    };
    if seller.front_of(&offer.address).is_none() {
        return Err(refused(format!(
            "{} is not a page of {}: its hosts are {}",
            offer.address,
            seller.name,
            seller
                .fronts
                .iter()
                .map(|front| front.host.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    database.put_offer(&offer).map_err(|error| io(&error))
}

/// Sets where the repository's user is.
pub fn set_place(database: &mut Database, place: &Place) -> Result<bool, BuyError> {
    if let Some(problem) = place.problems().first() {
        return Err(BuyError::Refused(problem.clone()));
    }
    if place.region.is_empty() && !place.currency.is_empty() {
        return Err(BuyError::Refused(
            "a currency goes with a region: DE, US".to_owned(),
        ));
    }
    database.put_place(place).map_err(|error| io(&error))
}

/// What is asked of a looking up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looking<'a> {
    pub place: &'a Place,
    /// Only the lines of these components, when any are named.
    pub refs: &'a [String],
    /// Only these sellers, when any are named.
    pub only: &'a [String],
    /// How many of a part's pages are read at most.
    pub pages: u32,
    pub ask: Option<Ask>,
    pub today: &'a str,
}

/// The most pages read for one part: a few, as the sellers' terms ask.
pub const PAGES: u32 = 4;

/// What a looking up did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Looked {
    /// A sentence or more for each line looked at.
    pub said: Vec<String>,
    /// The offers read, to be kept.
    pub offers: Vec<Offer>,
    /// How many lines are still only needs, and were not looked up.
    pub needs: u32,
}

/// Looks up where the real parts of a bill are sold in a region: two
/// searches for each part, by its maker and number and by its number
/// with the hosts of the region's sellers, and a read of the
/// pages found on the hosts of sellers that send to the region, one for
/// a seller and `pages` at most. What a page states is given back as
/// an offer for the backend to keep; what it does not state is said.
///
/// A line that is still a need is not looked up: there is no number to
/// look for, and none is chosen here.
pub async fn look_up(
    keys: &Keys,
    sellers: &[Seller],
    bom: &Bom,
    catalogue: &[Part],
    looking: &Looking<'_>,
) -> Result<Looked, BuyError> {
    let place = looking.place;
    if place.region.is_empty() {
        return Err(BuyError::Refused(
            "say where you are: `daudio bom region DE`, or `--region DE` for this once".to_owned(),
        ));
    }
    if let Some(problem) = place.problems().first() {
        return Err(BuyError::Refused(problem.clone()));
    }
    let pages = looking.pages.clamp(1, PAGES);
    for name in looking.only {
        if !sellers.iter().any(|seller| seller.id == *name) {
            return Err(BuyError::Refused(format!(
                "there is no seller `{name}`; `daudio bom sellers` lists them"
            )));
        }
    }
    let serving: Vec<&Seller> = sellers
        .iter()
        .filter(|seller| looking.only.is_empty() || looking.only.contains(&seller.id))
        .filter(|seller| seller.front_for(&place.region).is_some())
        .collect();
    if serving.is_empty() {
        return Err(BuyError::Refused(format!(
            "no seller of the catalogue says it sends to {}: add one with `daudio bom seller`",
            place.region
        )));
    }
    for reference in looking.refs {
        if !bom
            .lines
            .iter()
            .any(|line| line.refs.iter().any(|had| had == reference))
        {
            return Err(BuyError::Refused(format!(
                "there is no {reference} in the bill of materials"
            )));
        }
    }
    let mut looked = Looked::default();
    for line in bom.lines.iter().filter(|line| line.fit) {
        if !looking.refs.is_empty()
            && !line
                .refs
                .iter()
                .any(|reference| looking.refs.contains(reference))
        {
            continue;
        }
        let refs = line.refs.join(", ");
        let part = catalogue
            .iter()
            .find(|part| !line.part.is_empty() && part.id.eq_ignore_ascii_case(&line.part))
            .filter(|part| part.manufacturer != "any" && !part.number.trim().is_empty());
        let Some(part) = part else {
            looked.needs += 1;
            looked.said.push(format!(
                "{refs}: still only a need ({}); there is no maker's number to look for",
                line.description
            ));
            continue;
        };
        let query = format!("{} {}", part.manufacturer, part.number);
        let found = match search(keys, &query, What::Part, looking.ask, Some(20)).await {
            Ok(found) => found,
            Err(error) => {
                // Nothing can be asked at all: that is the answer.
                if looked.said.is_empty() {
                    return Err(BuyError::Refused(error.to_string()));
                }
                looked.said.push(format!(
                    "{refs}: {} was not searched for: {error}",
                    part.number
                ));
                continue;
            }
        };
        // And once more with the hosts of the region's sellers named,
        // which is what brings their own pages up.
        let mut hosts = part.number.clone();
        for seller in &serving {
            if let Some(front) = seller.front_for(&place.region)
                && hosts.len() + front.host.len() < 380
            {
                hosts.push(' ');
                hosts.push_str(front.host.strip_prefix("www.").unwrap_or(&front.host));
            }
        }
        let mut results = found.found.clone();
        let mut notes = found.notes.clone();
        match search(keys, &hosts, What::Any, looking.ask, Some(20)).await {
            Ok(more) => {
                for result in more.found {
                    if !results.iter().any(|had| had.address == result.address) {
                        results.push(result);
                    }
                }
            }
            Err(error) => notes.push(format!("the sellers' hosts were not searched: {error}")),
        }
        let mut seen: Vec<&str> = Vec::new();
        let mut said: Vec<String> = Vec::new();
        for result in &results {
            if seen.len() >= pages as usize {
                break;
            }
            let Some((seller, front)) = serving.iter().find_map(|seller| {
                seller
                    .front_of(&result.address)
                    .filter(|front| front.serves(&place.region))
                    .map(|front| (*seller, front))
            }) else {
                continue;
            };
            if seen.contains(&seller.id.as_str()) {
                continue;
            }
            seen.push(&seller.id);
            let page = match read(keys, &result.address, None, PAGE_CHARS).await {
                Ok(page) => page,
                Err(error) => {
                    said.push(format!("{}: its page was not read: {error}", seller.name));
                    continue;
                }
            };
            let stated = match read_page(&page.text, &part.number, &front.currency) {
                Ok(stated) => stated,
                Err(problem) => {
                    said.push(format!("{}: {problem} ({})", seller.name, result.address));
                    continue;
                }
            };
            let unread = stated.unread.clone();
            let offer = stated.offer(
                &part.id,
                &seller.id,
                &result.address,
                &front.currency,
                looking.today,
                page.provider.name(),
            );
            if let Some(problem) = offer.problems().first() {
                said.push(format!(
                    "{}: what its page stated cannot be kept: {problem}",
                    seller.name
                ));
                continue;
            }
            // A page that names the part and states neither a price nor
            // how many there are offers nothing: a datasheet, a list.
            if offer.breaks.is_empty() && offer.stock.is_none() {
                said.push(format!(
                    "{}: its page names it and states neither a price nor how many it has, \
                     as read: nothing is kept ({})",
                    seller.name, offer.address
                ));
                continue;
            }
            let mut sentence = format!("{}: ", seller.name);
            match offer.breaks.first() {
                Some(first) => sentence.push_str(&format!(
                    "{} for {} {} each{}",
                    first.quantity,
                    first.each,
                    offer.currency,
                    if offer.breaks.len() > 1 {
                        format!(
                            ", and {} more price{} by quantity",
                            offer.breaks.len() - 1,
                            if offer.breaks.len() == 2 { "" } else { "s" }
                        )
                    } else {
                        String::new()
                    }
                )),
                None => sentence.push_str("no price stated"),
            }
            match offer.stock {
                Some(0) => sentence.push_str("; none in stock"),
                Some(stock) => sentence.push_str(&format!("; {stock} in stock")),
                None => {}
            }
            if !unread.is_empty() {
                sentence.push_str(&format!(
                    "; not stated on the page as read: {}",
                    unread.join(", ")
                ));
            }
            sentence.push_str(&format!(" ({})", offer.address));
            looked.offers.push(offer);
            said.push(sentence);
        }
        for seller in &serving {
            if !seen.contains(&seller.id.as_str())
                && let Some(address) = seller
                    .front_for(&place.region)
                    .and_then(|front| front.search_for(&part.number))
            {
                said.push(format!(
                    "{}: no page of it was among what was found; search it: {address}",
                    seller.name
                ));
            }
        }
        for note in &notes {
            said.push(format!("note: {note}"));
        }
        looked.said.push(format!(
            "{refs}: {} {}\n    {}",
            part.manufacturer,
            part.number,
            said.join("\n    ")
        ));
    }
    Ok(looked)
}

/// What the page of a part states that confirms it: that it names the
/// maker's number, and the part's status if it says. Reads the page
/// through a search provider.
pub async fn confirmed(keys: &Keys, part: &Part, address: &str) -> Result<Confirmed, BuyError> {
    if part.manufacturer == "any" || part.number.trim().is_empty() {
        return Err(BuyError::Refused(format!(
            "{} is a class of part, not a maker's number: there is nothing to confirm",
            part.id
        )));
    }
    let page = read(keys, address, None, PAGE_CHARS)
        .await
        .map_err(|error| BuyError::Refused(error.to_string()))?;
    let stated = read_page(&page.text, &part.number, "USD").map_err(BuyError::Refused)?;
    let lower = page.text.to_lowercase();
    Ok(Confirmed {
        address: page.address,
        names_maker: lower.contains(&part.manufacturer.to_lowercase()),
        status: stated.status,
    })
}

/// What a page confirmed of a part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmed {
    pub address: String,
    /// Whether the page also names the maker.
    pub names_maker: bool,
    /// `active`, `nrnd`, `last_buy`, `obsolete`, or empty where the
    /// page does not say.
    pub status: String,
}
