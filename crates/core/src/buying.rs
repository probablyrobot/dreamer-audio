//! Where the parts of a bill of materials can be bought
//! (`docs/buying.md`): sellers, what each offers a part for, and what to
//! buy from whom for a region.
//!
//! Nothing here asks anybody anything. A seller is a record, an offer is
//! what one page said on one day, and `read_page` takes from a page's
//! text only what it states in a form it knows, each with the words it
//! was read from: what it does not find is not known, and is filled in
//! nowhere. No price is converted from one currency to another, since
//! no rate is looked up.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::bom::{Bom, money, money_text};
use crate::parts::{Part, is_address};

/// After how many days an offer is called stale. Ours: prices and stock
/// of small parts move within weeks.
pub const STALE_DAYS: i64 = 14;

/// The builds a whole bill is costed for.
pub const BUILDS: [u32; 3] = [1, 5, 10];

/// How a whole bill is split among sellers.
pub const PREFERENCES: [&str; 2] = ["lowest", "fewest"];

/// The members of the European Union, for a seller that says it ships
/// to the EU.
const EU: [&str; 27] = [
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "DE", "GR", "HU", "IE", "IT", "LV",
    "LT", "LU", "MT", "NL", "PL", "PT", "RO", "SK", "SI", "ES", "SE",
];

/// What a country pays in. Short, and ours: a region that is not here
/// says its currency itself.
const CURRENCIES: [(&str, &str); 37] = [
    ("AT", "EUR"),
    ("BE", "EUR"),
    ("BG", "EUR"),
    ("HR", "EUR"),
    ("CY", "EUR"),
    ("EE", "EUR"),
    ("FI", "EUR"),
    ("FR", "EUR"),
    ("DE", "EUR"),
    ("GR", "EUR"),
    ("IE", "EUR"),
    ("IT", "EUR"),
    ("LV", "EUR"),
    ("LT", "EUR"),
    ("LU", "EUR"),
    ("MT", "EUR"),
    ("NL", "EUR"),
    ("PT", "EUR"),
    ("SK", "EUR"),
    ("SI", "EUR"),
    ("ES", "EUR"),
    ("US", "USD"),
    ("GB", "GBP"),
    ("CH", "CHF"),
    ("CA", "CAD"),
    ("AU", "AUD"),
    ("NZ", "NZD"),
    ("JP", "JPY"),
    ("SE", "SEK"),
    ("NO", "NOK"),
    ("DK", "DKK"),
    ("PL", "PLN"),
    ("CZ", "CZK"),
    ("HU", "HUF"),
    ("RO", "RON"),
    ("RS", "RSD"),
    ("BA", "BAM"),
];

fn line(text: &str) -> String {
    text.replace(|c: char| c.is_control(), " ")
}

/// What is wrong with a region: it is a country, as two capital letters.
pub fn region_problem(region: &str) -> Option<String> {
    (region.len() != 2 || !region.bytes().all(|b| b.is_ascii_uppercase())).then(|| {
        format!(
            "a region is a country as two capital letters (DE, US, GB); `{}` is not one",
            line(region)
        )
    })
}

fn currency_problem(currency: &str) -> Option<String> {
    (currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()))
        .then(|| "a currency is three capital letters: EUR, USD, GBP".to_owned())
}

/// What a country pays in, where the short table says.
pub fn currency_of(region: &str) -> Option<&'static str> {
    CURRENCIES
        .iter()
        .find(|(country, _)| *country == region)
        .map(|(_, currency)| *currency)
}

/// Where somebody is, and what they pay in.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    /// A country: `DE`. Empty when nobody said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub region: String,
    /// `EUR`. Empty when it follows from the region.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub currency: String,
}

impl Place {
    pub fn is_empty(&self) -> bool {
        self.region.is_empty() && self.currency.is_empty()
    }

    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        if !self.region.is_empty() {
            found.extend(region_problem(&self.region));
        }
        if !self.currency.is_empty() {
            found.extend(currency_problem(&self.currency));
        }
        found
    }

    /// The currency said, else the region's.
    pub fn pays_in(&self) -> Option<String> {
        if self.currency.is_empty() {
            currency_of(&self.region).map(str::to_owned)
        } else {
            Some(self.currency.clone())
        }
    }

    /// This place, with what it does not say taken from another: a
    /// project's from the repository's.
    pub fn or(&self, other: &Place) -> Place {
        if self.region.is_empty() {
            Place {
                region: other.region.clone(),
                currency: if self.currency.is_empty() {
                    other.currency.clone()
                } else {
                    self.currency.clone()
                },
            }
        } else {
            self.clone()
        }
    }
}

/// One of a seller's shops on the web: a host, whom it sells to and in
/// what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Front {
    /// `www.example.de`.
    pub host: String,
    /// The countries it says it sends to: `DE`, `EU` for the Union's
    /// members, `*` for everywhere it does not except.
    pub countries: Vec<String>,
    /// What its pages price in.
    pub currency: String,
    /// The address of a search for a part there, with `{number}` where
    /// the part's number goes. Empty when its form was not read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub search: String,
    /// `incl` or `excl`: whether the prices it shows hold the tax, where
    /// it says.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vat: String,
}

impl Front {
    /// Whether it says it sends to a country.
    pub fn serves(&self, region: &str) -> bool {
        self.countries.iter().any(|country| {
            country == region || country == "*" || (country == "EU" && EU.contains(&region))
        })
    }

    /// Where a part is searched for there.
    pub fn search_for(&self, number: &str) -> Option<String> {
        if self.search.is_empty() {
            return None;
        }
        let mut written = String::new();
        for byte in number.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                written.push(byte as char);
            } else {
                write!(written, "%{byte:02X}").ok();
            }
        }
        Some(self.search.replace("{number}", &written))
    }
}

/// Somebody who sells parts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seller {
    /// `mouser`, `musikding`.
    pub id: String,
    pub name: String,
    pub fronts: Vec<Front>,
    /// What it is for: `general`, `pedal`, `tube`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    /// Whether it sells one of a thing with no minimum order: `yes`,
    /// `no`, or empty where its pages were not found to say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub small: String,
    /// How a line of its quick order is written, with `{number}` and
    /// `{quantity}`: `{number},{quantity}`. Empty when it has none, or
    /// its form was not read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub paste: String,
    /// The file types its bill-of-materials upload takes, as it says:
    /// `csv xlsx`. Empty when it has none, or it was not read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub upload: String,
    /// Where to start an order there: the page of its quick order or
    /// its upload.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub order: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// The pages of its own these were read from.
    pub source: String,
    /// The day they were read.
    pub read: String,
}

fn is_day(text: &str) -> bool {
    days_of(text).is_some()
}

/// The days from the first of March of the year 0 to a day written
/// `2027-01-31`.
fn days_of(day: &str) -> Option<i64> {
    let bytes = day.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let number = |text: &str| {
        text.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| text.parse::<i64>().ok())
            .flatten()
    };
    let (year, month, date) = (number(&day[..4])?, number(&day[5..7])?, number(&day[8..])?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&date) {
        return None;
    }
    let (year, month) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    Some(365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + date - 1)
}

/// How many days lie from one day to a later one.
pub fn days_between(from: &str, to: &str) -> Option<i64> {
    Some(days_of(to)? - days_of(from)?)
}

fn name_problem(what: &str, id: &str) -> Option<String> {
    let fits = !id.is_empty()
        && id.len() <= 40
        && id.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    (!fits).then(|| {
        format!(
            "`{}` is not a name for {what}: use small letters, digits and `-`",
            line(id)
        )
    })
}

fn host_problem(host: &str) -> Option<String> {
    let fits = !host.is_empty()
        && host.len() <= 100
        && host.contains('.')
        && host
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.');
    (!fits).then(|| {
        format!(
            "`{}` is not a host: www.example.com, with no scheme and no path",
            line(host)
        )
    })
}

fn one_line(what: &str, text: &str, most: usize) -> Option<String> {
    (text.chars().any(char::is_control) || text.chars().count() > most)
        .then(|| format!("{what} is one line of text, of at most {most} characters"))
}

/// Whether an address is on a host, or on a name under it.
pub fn on_host(address: &str, host: &str) -> bool {
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))
        .unwrap_or("");
    let at = rest.split(['/', '?', '#']).next().unwrap_or("");
    let at = at.rsplit('@').next().unwrap_or("");
    let at = at.split(':').next().unwrap_or("").to_ascii_lowercase();
    let bare = host.strip_prefix("www.").unwrap_or(host);
    at == host || at == bare || at.ends_with(&format!(".{bare}"))
}

impl Seller {
    pub fn problems(&self) -> Vec<String> {
        let mut found: Vec<String> = name_problem("a seller", &self.id).into_iter().collect();
        if self.name.trim().is_empty() {
            found.push("a seller has a name".to_owned());
        }
        found.extend(one_line("the name", &self.name, 80));
        found.extend(one_line("the notes", &self.notes, 400));
        if self.fronts.is_empty() {
            found.push("a seller has a shop on the web: a host, countries and a currency".into());
        }
        for front in &self.fronts {
            found.extend(host_problem(&front.host));
            found.extend(currency_problem(&front.currency));
            if front.countries.is_empty() {
                found.push(format!(
                    "{} says which countries it sends to: DE, EU, or * for everywhere",
                    line(&front.host)
                ));
            }
            for country in &front.countries {
                if country != "*" && country != "EU" {
                    found.extend(region_problem(country));
                }
            }
            if !front.search.is_empty()
                && (!is_address(&front.search)
                    || !front.search.contains("{number}")
                    || !on_host(&front.search, &front.host))
            {
                found.push(format!(
                    "the search of {} is an address on it with {{number}} where the part goes",
                    line(&front.host)
                ));
            }
            if !matches!(front.vat.as_str(), "" | "incl" | "excl") {
                found.push("whether prices hold the tax is `incl` or `excl`".to_owned());
            }
        }
        for kind in &self.kinds {
            if !matches!(kind.as_str(), "general" | "pedal" | "tube") {
                found.push(format!(
                    "`{}` is not what a seller is for: general, pedal or tube",
                    line(kind)
                ));
            }
        }
        if !matches!(self.small.as_str(), "" | "yes" | "no") {
            found.push("whether it sells one of a thing is `yes` or `no`".to_owned());
        }
        if !self.paste.is_empty()
            && (!self.paste.contains("{number}")
                || !self.paste.contains("{quantity}")
                || self.paste.chars().any(char::is_control)
                || self.paste.len() > 80)
        {
            found.push(
                "a quick order's line holds {number} and {quantity}: `{number},{quantity}`"
                    .to_owned(),
            );
        }
        if self
            .upload
            .chars()
            .any(|c| !c.is_ascii_lowercase() && c != ' ')
        {
            found.push("the files an upload takes are their endings: `csv xlsx`".to_owned());
        }
        if !self.order.is_empty()
            && (!is_address(&self.order)
                || !self
                    .fronts
                    .iter()
                    .any(|front| on_host(&self.order, &front.host)))
        {
            found.push("where an order is started is an address on one of its hosts".to_owned());
        }
        if self.source.trim().is_empty() || self.source.chars().any(char::is_control) {
            found.push("a seller's record says which of its own pages it was read from".to_owned());
        }
        if !is_day(&self.read) {
            found.push("the day a seller's pages were read is written as 2027-01-31".to_owned());
        }
        found
    }

    /// Its shop for a country: one that names the country before one
    /// that sends everywhere.
    pub fn front_for(&self, region: &str) -> Option<&Front> {
        self.fronts
            .iter()
            .find(|front| front.countries.iter().any(|country| country == region))
            .or_else(|| self.fronts.iter().find(|front| front.serves(region)))
    }

    /// Its shop an address is on.
    pub fn front_of(&self, address: &str) -> Option<&Front> {
        self.fronts
            .iter()
            .find(|front| on_host(address, &front.host))
    }
}

/// The sellers that come with the app, as their own pages were read.
pub fn seed() -> Vec<Seller> {
    serde_json::from_str(include_str!("../parts/sellers.json")).expect("the sellers' seed is JSON")
}

/// So many for so much each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Break {
    pub quantity: u32,
    /// For one: `0.12`.
    pub each: String,
}

/// What one page of one seller said of one part on one day.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    /// The catalogue's part.
    pub part: String,
    pub seller: String,
    /// The page.
    pub address: String,
    pub currency: String,
    /// Its prices by quantity, the fewest first. None when the page
    /// stated none that could be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub breaks: Vec<Break>,
    /// How many it said it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock: Option<u32>,
    /// The fewest it sells, and in steps of how many.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiple: Option<u32>,
    /// How long it takes when there is none: `26 Weeks`, as said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lead: String,
    /// `active`, `nrnd`, `last_buy` or `obsolete`, where the page said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    /// `incl` or `excl`, where the page said whether the tax is in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vat: String,
    /// The day the page was read.
    pub read: String,
    /// Who read it: `parallel`, `exa`, or `hand` for a person or an
    /// agent that read the page itself.
    pub by: String,
    /// The page's own words each of these was read from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quotes: Vec<String>,
}

impl Offer {
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        if self.part.trim().is_empty() || self.part.chars().any(char::is_control) {
            found.push("an offer is of a part of the catalogue".to_owned());
        }
        found.extend(name_problem("a seller", &self.seller));
        if !is_address(&self.address) {
            found.push("an offer says the page it was read on: https://...".to_owned());
        }
        found.extend(currency_problem(&self.currency));
        let mut last = 0;
        for step in &self.breaks {
            if step.quantity == 0 || step.quantity <= last {
                found.push(
                    "the prices of an offer are by quantity, the fewest first, none twice"
                        .to_owned(),
                );
                break;
            }
            last = step.quantity;
            if money(&step.each).is_none_or(|amount| amount <= 0) {
                found.push(format!(
                    "a price is an amount such as 0.12 or 14, with at most four places; `{}` \
                     is not one",
                    line(&step.each)
                ));
            }
        }
        if self.minimum == Some(0) || self.multiple == Some(0) {
            found.push("the fewest sold, and the step, are 1 or more".to_owned());
        }
        if !matches!(
            self.status.as_str(),
            "" | "active" | "nrnd" | "last_buy" | "obsolete"
        ) {
            found.push("a part's status is active, nrnd, last_buy or obsolete".to_owned());
        }
        if !matches!(self.vat.as_str(), "" | "incl" | "excl") {
            found.push("whether prices hold the tax is `incl` or `excl`".to_owned());
        }
        found.extend(one_line("how long it takes", &self.lead, 80));
        if !is_day(&self.read) {
            found.push("the day an offer was read is written as 2027-01-31".to_owned());
        }
        if !matches!(self.by.as_str(), "parallel" | "exa" | "hand") {
            found.push("an offer was read by parallel, exa or hand".to_owned());
        }
        if self.quotes.len() > 12 {
            found.push("an offer keeps at most 12 of the page's lines".to_owned());
        }
        for quote in &self.quotes {
            found.extend(one_line("a line of the page", quote, 200));
        }
        found
    }

    /// How many are bought to have a number of them: the fewest it
    /// sells, in its steps, and no fewer than its first price is for.
    pub fn bought(&self, wanted: u32) -> u32 {
        let mut buy = wanted.max(self.minimum.unwrap_or(1));
        if let Some(first) = self.breaks.first() {
            buy = buy.max(first.quantity);
        }
        match self.multiple {
            Some(step) if step > 1 => buy.div_ceil(step) * step,
            _ => buy,
        }
    }

    /// What one costs when so many are bought, in ten-thousandths.
    pub fn each_at(&self, bought: u32) -> Option<i64> {
        self.breaks
            .iter()
            .rev()
            .find(|step| step.quantity <= bought)
            .and_then(|step| money(&step.each))
    }

    /// `3 days old`, and whether that is stale.
    pub fn age(&self, today: &str) -> (String, bool) {
        match days_between(&self.read, today) {
            Some(0) => ("read today".to_owned(), false),
            Some(1) => ("1 day old".to_owned(), false),
            Some(days) if days > 1 => (format!("{days} days old"), days > STALE_DAYS),
            _ => (format!("read {}", self.read), false),
        }
    }
}

/// What a page's text stated of a part.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageRead {
    pub currency: Option<String>,
    pub breaks: Vec<Break>,
    pub stock: Option<u32>,
    pub minimum: Option<u32>,
    pub multiple: Option<u32>,
    pub lead: String,
    pub status: String,
    pub vat: String,
    /// The page's own lines these were read from.
    pub quotes: Vec<String>,
    /// What was looked for and not found, in words.
    pub unread: Vec<String>,
}

/// Where a part's number stands in a text as a word of its own: not
/// inside a longer number.
fn names(text: &str, number: &str) -> Option<usize> {
    let (text, number) = (text.to_ascii_lowercase(), number.to_ascii_lowercase());
    if number.is_empty() {
        return None;
    }
    let part_of_word = |c: char| c.is_ascii_alphanumeric();
    let mut from = 0;
    while let Some(at) = text[from..].find(&number) {
        let (start, end) = (from + at, from + at + number.len());
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if !before.is_some_and(part_of_word) && !after.is_some_and(part_of_word) {
            return Some(start);
        }
        from = end;
    }
    None
}

/// A whole number as a page writes one: `1,676`, `1.676`, `25 100`.
fn count(text: &str) -> Option<u32> {
    let text = text.trim();
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let grouped = text
        .split([',', '.', '\u{a0}', ' ', '\''])
        .enumerate()
        .all(|(at, group)| {
            group.bytes().all(|b| b.is_ascii_digit())
                && if at == 0 {
                    (1..=3).contains(&group.len())
                } else {
                    group.len() == 3
                }
        });
    let plain = text.bytes().all(|b| b.is_ascii_digit());
    if digits.is_empty() || digits.len() > 9 || !(plain || grouped) {
        return None;
    }
    digits.parse().ok()
}

/// An amount as a page writes one, as money has it: `0.7378`, `0,52`,
/// `27.50000`, `1.234,50`. One that could be read two ways is not read.
fn amount(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty()
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b',')
    {
        return None;
    }
    let mark = match (text.rfind('.'), text.rfind(',')) {
        (Some(dot), Some(comma)) => Some(dot.max(comma)),
        (Some(dot), None) => (text.matches('.').count() == 1).then_some(dot),
        (None, Some(comma)) => {
            let after = text.len() - comma - 1;
            // `1,676` may be a thousand and more: not read.
            if text.matches(',').count() != 1 || (after == 3 && !text.starts_with("0,")) {
                return None;
            }
            Some(comma)
        }
        (None, None) => None,
    };
    let (whole, places) = match mark {
        Some(at) => (&text[..at], &text[at + 1..]),
        None => (text, ""),
    };
    let whole: String = whole.chars().filter(char::is_ascii_digit).collect();
    let places = places.trim_end_matches('0');
    if whole.is_empty() || whole.len() > 9 || places.len() > 4 {
        return None;
    }
    if !places.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let written = format!("{whole}.{places:0<2}");
    money(&written).filter(|amount| *amount > 0)?;
    Some(written)
}

const SIGNS: [(&str, &str); 4] = [("€", "EUR"), ("£", "GBP"), ("$", "$"), ("¥", "JPY")];
const CODES: [&str; 14] = [
    "EUR", "USD", "GBP", "CHF", "CAD", "AUD", "NZD", "JPY", "SEK", "NOK", "DKK", "PLN", "CZK",
    "HUF",
];

/// The prices in a line: each an amount with the currency written at
/// it, and where in the line it stands.
fn prices(text: &str) -> Vec<(usize, String, String)> {
    let is_amount = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
    let mut found = Vec::new();
    let mut marks: Vec<(usize, usize, &str)> = Vec::new();
    for (sign, currency) in SIGNS {
        marks.extend(
            text.match_indices(sign)
                .map(|(at, _)| (at, sign.len(), currency)),
        );
    }
    for code in CODES {
        for (at, _) in text.match_indices(code) {
            let alone = !text[..at]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
                && !text[at + 3..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric);
            if alone {
                marks.push((at, 3, code));
            }
        }
    }
    marks.sort();
    for (at, length, currency) in marks {
        // The amount after the mark, else the one before it.
        let after = text[at + length..].trim_start();
        let run: String = after.chars().take_while(|c| is_amount(*c)).collect();
        let run = run.trim_end_matches(['.', ',']);
        let before = text[..at].trim_end();
        let back: String = before
            .chars()
            .rev()
            .take_while(|c| is_amount(*c))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let back = back.trim_start_matches(['.', ',']);
        let (start, text) = if run.is_empty() {
            (before.len() - back.len(), back)
        } else {
            (at, run)
        };
        if let Some(written) = amount(text) {
            found.push((start, currency.to_owned(), written));
        }
    }
    found.sort();
    found.dedup();
    found
}

const NOT_A_PRICE: [&str; 20] = [
    "shipping",
    "versand",
    "delivery",
    "lieferung",
    "free",
    "frei",
    "save",
    "spar",
    "total",
    "gesamt",
    "ext.",
    "subtotal",
    "cart",
    "basket",
    "warenkorb",
    "order over",
    "orders over",
    "bestellwert",
    "coupon",
    "discount",
];

/// A quantity at the head of a price: `25`, `25+`, `25 pcs.`, `ab 25`,
/// `25 Stück`.
fn quantity_of(text: &str) -> Option<u32> {
    let text = text
        .trim()
        .trim_matches(['|', ':', '*', ' '])
        .to_ascii_lowercase();
    let text = text.strip_prefix("ab ").unwrap_or(&text);
    let text = text.strip_prefix("from ").unwrap_or(text);
    let digits: String = text
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .collect();
    let rest = text[digits.len()..].trim().trim_matches(['|', ':', ' ']);
    let fits = matches!(
        rest,
        "" | "+"
            | "pcs."
            | "pcs"
            | "pc."
            | "pc"
            | "stück"
            | "stk."
            | "stk"
            | "st."
            | "units"
            | "unit"
            | "ea"
            | "ea."
            | "pieces"
            | "piece"
    );
    if !fits {
        return None;
    }
    count(digits.trim_end_matches(['.', ','])).filter(|quantity| (1..=1_000_000).contains(quantity))
}

fn quote(lines: &[&str]) -> String {
    let joined = lines
        .iter()
        .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join(" / ");
    line(&joined).chars().take(200).collect()
}

/// The number after a label in a line, or in the next: `In Stock:
/// 1,676`, `Minimum: 1`.
fn after_label(lines: &[&str], at: usize, label: &str) -> Option<(u32, String)> {
    let lower = lines[at].to_ascii_lowercase();
    let from = lower.find(label)? + label.len();
    let rest = lines[at][from..].trim_start_matches([':', ' ', '|', '*']);
    let run: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .collect();
    if let Some(number) = count(run.trim_end_matches(['.', ','])) {
        return Some((number, quote(&[lines[at]])));
    }
    if !rest.trim().is_empty() {
        return None;
    }
    let next = lines.get(at + 1)?;
    let run: String = next
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .collect();
    count(run.trim_end_matches(['.', ','])).map(|number| (number, quote(&[lines[at], next])))
}

/// What a seller's page states of a part, from its text as a search
/// provider gives it. `paid_in` is what the shop prices in, which says
/// which dollar a `$` is.
///
/// The page is read from where it first names the part's number, and
/// no line that links to another page is read: a price there is some
/// other thing's. Of the prices only the first list is taken, to its
/// first line that cannot be read, and of the rest the first of each.
pub fn read_page(text: &str, number: &str, paid_in: &str) -> Result<PageRead, String> {
    // A provider writes a page as Markdown: `0\.7378`, `**14**`.
    let text = text.replace("**", "").replace('\\', "");
    let Some(from) = names(&text, number) else {
        return Err(format!("the page does not name {}", line(number)));
    };
    let from = text[..from].rfind('\n').map_or(0, |at| at + 1);
    let mut lines: Vec<&str> = Vec::new();
    for text in text[from..].lines() {
        let text = text.trim();
        if !text.is_empty() && !text.contains("](") {
            lines.push(text);
        }
    }
    let mut read = PageRead::default();
    let dollar = |currency: String| {
        if currency == "$" {
            if paid_in.ends_with('D') {
                paid_in
            } else {
                "USD"
            }
            .to_owned()
        } else {
            currency
        }
    };

    // The prices: the first list of quantities with a price each.
    let mut last = 0;
    let mut at = 0;
    while at < lines.len() {
        let lower = lines[at].to_ascii_lowercase();
        let skipped = NOT_A_PRICE.iter().any(|word| lower.contains(word));
        let here = prices(lines[at]);
        let mut step = None;
        // `|10 |$0.452 |$4.52 |`: the second is the first times the
        // quantity, to a cent, or the line is not a price by quantity.
        let extended = here.len() == 2
            && quantity_of(&lines[at][..here[0].0]).is_some_and(|quantity| {
                match (money(&here[0].2), money(&here[1].2)) {
                    (Some(each), Some(all)) => (each * i64::from(quantity) - all).abs() <= 100,
                    _ => false,
                }
            });
        if !skipped && (here.len() == 1 || extended) {
            let (start, currency, each) = &here[0];
            if let Some(quantity) = quantity_of(&lines[at][..*start]) {
                // `10 pcs. 0.69 €`, `| 10 | $0.45 |`, `1 : $27.50`.
                step = Some((
                    quantity,
                    currency.clone(),
                    each.clone(),
                    quote(&[lines[at]]),
                ));
            } else if at > 0
                && lines[at][..*start].trim_matches(['|', ' ', '*']).is_empty()
                && let Some(quantity) = quantity_of(lines[at - 1])
            {
                // `25 pcs.` and under it `0.6902 €`.
                step = Some((
                    quantity,
                    currency.clone(),
                    each.clone(),
                    quote(&[lines[at - 1], lines[at]]),
                ));
            }
        }
        match step {
            Some((quantity, currency, each, said)) => {
                let currency = dollar(currency);
                if quantity <= last || read.currency.as_ref().is_some_and(|had| *had != currency) {
                    // Another list begins: some other thing's.
                    break;
                }
                last = quantity;
                read.currency = Some(currency);
                read.breaks.push(Break { quantity, each });
                if read.quotes.len() < 6 {
                    read.quotes.push(said);
                }
            }
            // A line with money in it that is no step of the list ends
            // it: none is skipped to go on with the next.
            None if !read.breaks.is_empty()
                && (SIGNS.iter().any(|(sign, _)| lines[at].contains(sign))
                    || CODES.iter().any(|code| lines[at].contains(code))) =>
            {
                break;
            }
            None => {}
        }
        at += 1;
    }
    // Else one price that the page calls the price of one.
    if read.breaks.is_empty() {
        const PRICE_OF_ONE: [&str; 8] = [
            "unit price",
            "price",
            "preis",
            "each",
            "per unit",
            "stückpreis",
            "/ pc",
            "per piece",
        ];
        for at in 0..lines.len() {
            let lower = lines[at].to_ascii_lowercase();
            if NOT_A_PRICE.iter().any(|word| lower.contains(word)) {
                continue;
            }
            let here = prices(lines[at]);
            if here.len() != 1 {
                continue;
            }
            // The line calls it the price of one, or is nothing but a
            // price under a line that is not about something else.
            let alone = lines[at][..here[0].0]
                .trim_matches(['|', ' ', '*'])
                .is_empty()
                && lines[at].chars().all(|c| {
                    !c.is_alphabetic() || CODES.iter().any(|code| lines[at].contains(code))
                });
            let labelled = PRICE_OF_ONE.iter().any(|word| lower.contains(word))
                || (alone
                    && (at == 0 || {
                        let above = lines[at - 1].to_ascii_lowercase();
                        !NOT_A_PRICE.iter().any(|word| above.contains(word))
                    }));
            if labelled {
                let (_, currency, each) = here[0].clone();
                read.currency = Some(dollar(currency));
                read.breaks.push(Break { quantity: 1, each });
                read.quotes.push(if lower.len() < 30 && at > 0 {
                    quote(&[lines[at - 1], lines[at]])
                } else {
                    quote(&[lines[at]])
                });
                break;
            }
        }
    }
    if read.breaks.is_empty() {
        read.unread.push("a price".to_owned());
    }

    for at in 0..lines.len() {
        let lower = lines[at].to_ascii_lowercase();
        if read.stock.is_none() {
            let labelled = [
                "in stock:",
                "in-stock:",
                "stock:",
                "available:",
                "auf lager:",
                "lagerbestand:",
                "ab lager:",
            ]
            .iter()
            .find_map(|label| after_label(&lines, at, label));
            let counted = labelled.or_else(|| {
                // `14 In Stock`, `207 pcs. available`, `35 auf Lager`.
                let run: String = lower
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
                    .collect();
                let rest = lower[run.len()..].trim_start();
                let rest = rest
                    .strip_prefix("pcs.")
                    .or_else(|| rest.strip_prefix("stück"))
                    .unwrap_or(rest)
                    .trim_start();
                (rest.starts_with("in stock")
                    || rest.starts_with("available")
                    || rest.starts_with("auf lager"))
                .then(|| count(run.trim_end_matches(['.', ','])))
                .flatten()
                .map(|number| (number, quote(&[lines[at]])))
            });
            if let Some((number, said)) = counted {
                read.stock = Some(number);
                read.quotes.push(said);
            } else if lower.starts_with("out of stock") || lower.starts_with("nicht auf lager") {
                read.stock = Some(0);
                read.quotes.push(quote(&[lines[at]]));
            }
        }
        if read.minimum.is_none()
            && let Some((number, said)) = [
                "minimum:",
                "minimum order quantity:",
                "min. order:",
                "moq:",
                "mindestbestellmenge:",
            ]
            .iter()
            .find_map(|label| after_label(&lines, at, label))
            && number > 0
        {
            read.minimum = Some(number);
            read.quotes.push(said);
        }
        if read.multiple.is_none()
            && let Some((number, said)) = ["multiples:", "multiple:", "order multiple:"]
                .iter()
                .find_map(|label| after_label(&lines, at, label))
            && number > 0
        {
            read.multiple = Some(number);
            if !read.quotes.contains(&said) {
                read.quotes.push(said);
            }
        }
        if read.lead.is_empty() && lower.contains("lead time") {
            let said = lines[at]
                .rsplit(['|', ':'])
                .map(str::trim)
                .find(|piece| !piece.is_empty())
                .unwrap_or("");
            let lower = said.to_ascii_lowercase();
            let timed = ["week", "day", "woche", "tag"]
                .iter()
                .any(|word| lower.contains(word));
            if timed && said.starts_with(|c: char| c.is_ascii_digit()) && said.len() <= 40 {
                read.lead = line(said);
                read.quotes.push(quote(&[lines[at]]));
            }
        }
        if read.status.is_empty() {
            let label = ["part status", "lifecycle", "product status", "life cycle"]
                .iter()
                .find(|label| lower.contains(*label));
            if let Some(label) = label {
                let rest = lower[lower.find(label).unwrap_or(0) + label.len()..]
                    .trim_matches([':', ' ', '|', '*'])
                    .to_owned();
                let (said, lines_read) = if rest.is_empty() {
                    match lines.get(at + 1) {
                        Some(next) => (next.to_ascii_lowercase(), vec![lines[at], *next]),
                        None => (String::new(), vec![lines[at]]),
                    }
                } else {
                    (rest, vec![lines[at]])
                };
                let said = said.trim_matches([':', ' ', '|', '*']);
                let status = if said.starts_with("active") {
                    "active"
                } else if said.starts_with("not recommended")
                    || said.starts_with("not for new")
                    || said.starts_with("nrnd")
                {
                    "nrnd"
                } else if said.starts_with("last time buy") || said.starts_with("end of life") {
                    "last_buy"
                } else if said.starts_with("obsolete") || said.starts_with("discontinued") {
                    "obsolete"
                } else {
                    ""
                };
                if !status.is_empty() {
                    read.status = status.to_owned();
                    read.quotes.push(quote(&lines_read));
                }
            }
        }
        if read.vat.is_empty() {
            let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
            if has(&[
                "incl. vat",
                "including vat",
                "inkl. mwst",
                "incl. mwst",
                "inc. vat",
            ]) {
                read.vat = "incl".to_owned();
            } else if has(&[
                "excl. vat",
                "excluding vat",
                "ex vat",
                "ex. vat",
                "zzgl. mwst",
                "exkl. mwst",
                "exc. vat",
            ]) {
                read.vat = "excl".to_owned();
            }
            if !read.vat.is_empty() {
                read.quotes.push(quote(&[lines[at]]));
            }
        }
    }
    if read.stock.is_none() {
        read.unread.push("how many it has".to_owned());
    }
    read.quotes.truncate(12);
    Ok(read)
}

impl PageRead {
    /// The offer this is, of a part, on a seller's page.
    pub fn offer(
        self,
        part: &str,
        seller: &str,
        address: &str,
        paid_in: &str,
        day: &str,
        by: &str,
    ) -> Offer {
        Offer {
            part: part.to_owned(),
            seller: seller.to_owned(),
            address: address.to_owned(),
            currency: self.currency.unwrap_or_else(|| paid_in.to_owned()),
            breaks: self.breaks,
            stock: self.stock,
            minimum: self.minimum,
            multiple: self.multiple,
            lead: self.lead,
            status: self.status,
            vat: self.vat,
            read: day.to_owned(),
            by: by.to_owned(),
            quotes: self.quotes,
        }
    }
}

/// Whether a part's record names a real thing to order: a maker, the
/// maker's number, a datasheet, and the page it was confirmed on. What
/// is missing, in words; none when it does.
pub fn unresolved(part: &Part) -> Vec<String> {
    let mut missing = Vec::new();
    let class = part.manufacturer.trim().is_empty() || part.manufacturer == "any";
    if class {
        missing.push("a maker".to_owned());
    }
    if class || part.number.trim().is_empty() {
        missing.push("the maker's part number".to_owned());
    }
    if part.datasheet.trim().is_empty() {
        missing.push("a datasheet".to_owned());
    }
    if !part
        .params
        .get("confirmed")
        .is_some_and(|page| is_address(page))
        || !part
            .params
            .get("confirmed_on")
            .is_some_and(|day| is_day(day))
    {
        missing.push("the page and the day its number was confirmed on".to_owned());
    }
    missing
}

/// One seller's offer for a line, as it is read out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
    pub seller: String,
    pub name: String,
    pub address: String,
    pub currency: String,
    /// How many are bought to have what is needed.
    pub buy: u32,
    /// For one at that quantity, and for all: absent when the page
    /// stated no price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub each: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    /// `1676 in stock`, `none in stock`, `stock not stated`.
    pub stock: String,
    /// Whether it said it has as many as are bought; unknown when it
    /// stated no number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enough: Option<bool>,
    /// `3 days old`.
    pub age: String,
    pub stale: bool,
    /// Whether its price can be held against the others': it is in the
    /// currency asked for.
    pub comparable: bool,
    /// What else there is to say: more bought than needed, a lead time,
    /// the tax.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// All of it in a line, for a list.
    #[serde(default)]
    pub said: String,
}

/// A line of the bill, with where it can be bought.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuyLine {
    pub key: String,
    pub refs: Vec<String>,
    /// For all the builds.
    pub quantity: u32,
    pub part: String,
    /// The maker and the maker's number, when the part is a real one.
    pub maker: String,
    pub number: String,
    pub description: String,
    /// Whether it is a real, orderable part; else what is missing.
    pub resolved: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// `active`, `nrnd`, `last_buy`, `obsolete`, or empty where nothing
    /// says.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    /// The offers for the region, the best first.
    pub offers: Vec<Offered>,
    /// Which of them is bought, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<usize>,
    /// The line in a sentence: what is bought where, or why nothing.
    pub said: String,
    /// The same in a few words, for a table: `Pedalkram 0.25 EUR`.
    pub brief: String,
    /// Where each seller of the region can be searched for it, when
    /// there is no offer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub searches: Vec<Search>,
    /// Parts of the catalogue said to stand in for it, when it has no
    /// offer in the region.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternates: Vec<String>,
}

/// Where a seller is searched for a part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Search {
    pub seller: String,
    pub name: String,
    pub address: String,
}

/// What is bought from one seller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FromSeller {
    pub seller: String,
    pub name: String,
    pub lines: u32,
    pub currency: String,
    /// Of the lines that have a price.
    pub amount: String,
    /// How many of its lines have no price, so that the amount is short.
    pub unpriced: u32,
    /// Always `not known`: no page read says what sending costs.
    pub shipping: String,
    /// All of it in a line, for a list.
    #[serde(default)]
    pub said: String,
}

/// What to buy where, for a region.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Buying {
    pub region: String,
    pub currency: String,
    pub builds: u32,
    /// `lowest` or `fewest`.
    pub prefer: String,
    /// The sellers asked of, when not all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<String>,
    pub lines: Vec<BuyLine>,
    pub sellers: Vec<FromSeller>,
    /// The sellers that say they send to the region.
    pub serving: Vec<Search>,
    /// How many lines are still only needs: no real part with a maker's
    /// number confirmed on a page.
    pub needs: u32,
    /// How many have no offer in the region.
    pub unoffered: u32,
    /// How many are bought where the page did not say there are enough.
    pub short: u32,
    /// The whole of it in a line: `2 sellers; 0.46 EUR; 6 with no offer
    /// in DE; 6 still only needs`.
    pub brief: String,
    /// The longest lead time a chosen offer states, as said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub longest_lead: String,
    pub notes: Vec<String>,
}

impl FromSeller {
    /// It in a line: `Pedalkram: 1 line, 0.30 EUR; shipping not known`.
    pub fn said(&self) -> String {
        format!(
            "{}: {}, {} {}{}; shipping {}",
            self.name,
            plural(self.lines, "line", "lines"),
            self.amount,
            self.currency,
            if self.unpriced > 0 {
                format!(" without {} that have no price", self.unpriced)
            } else {
                String::new()
            },
            self.shipping
        )
    }
}

impl Offered {
    /// It in a line: `6 from Pedalkram at 0.05 EUR each, 0.30 EUR; 35 in
    /// stock, read today`.
    pub fn said(&self) -> String {
        match (&self.cost, &self.each) {
            (Some(cost), Some(each)) => format!(
                "{} from {} at {} {} each, {} {}; {}, {}",
                self.buy, self.name, each, self.currency, cost, self.currency, self.stock, self.age
            ),
            _ => format!(
                "{} from {}, price not stated; {}, {}",
                self.buy, self.name, self.stock, self.age
            ),
        }
    }
}

fn plural(count: u32, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// What is asked of a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked<'a> {
    pub place: &'a Place,
    pub builds: u32,
    pub prefer: &'a str,
    /// Only these sellers, when any are named.
    pub only: &'a [String],
    pub today: &'a str,
}

/// Works out what to buy where: for each fitted line of a bill the
/// offers of the sellers that send to the region, and one of them
/// chosen, by the lowest cost of each line or for the fewest sellers.
///
/// A price in another currency than the one asked for is shown and
/// never chosen over one that can be compared; an offer that said it
/// has none is passed over while another has some.
pub fn plan(
    bom: &Bom,
    catalogue: &[Part],
    sellers: &[Seller],
    offers: &[Offer],
    asked: &Asked,
) -> Result<Buying, String> {
    let place = asked.place;
    if place.region.is_empty() {
        return Err(
            "say where you are: `daudio bom region DE`, or `--region DE` for this once".to_owned(),
        );
    }
    if let Some(problem) = place.problems().first() {
        return Err(problem.clone());
    }
    let Some(currency) = place.pays_in() else {
        return Err(format!(
            "what {} pays in is not in the short table: say it, `daudio bom region {} \
             --currency XXX`",
            place.region, place.region
        ));
    };
    if !PREFERENCES.contains(&asked.prefer) {
        return Err(format!(
            "`{}` is not a way to split a bill: lowest (the least cost of each line) or fewest \
             (the fewest sellers)",
            line(asked.prefer)
        ));
    }
    if asked.builds == 0 || asked.builds > 1000 {
        return Err("the number of builds is from 1 to 1000".to_owned());
    }
    for name in asked.only {
        if !sellers.iter().any(|seller| seller.id == *name) {
            return Err(format!(
                "there is no seller `{}`; `daudio bom sellers` lists them",
                line(name)
            ));
        }
    }
    let serving: Vec<&Seller> = sellers
        .iter()
        .filter(|seller| asked.only.is_empty() || asked.only.contains(&seller.id))
        .filter(|seller| seller.front_for(&place.region).is_some())
        .collect();
    let mut buying = Buying {
        region: place.region.clone(),
        currency: currency.clone(),
        builds: asked.builds,
        prefer: asked.prefer.to_owned(),
        only: asked.only.to_vec(),
        ..Buying::default()
    };
    for seller in &serving {
        let front = seller
            .front_for(&place.region)
            .expect("it serves the region");
        buying.serving.push(Search {
            seller: seller.id.clone(),
            name: seller.name.clone(),
            address: format!("https://{}/", front.host),
        });
    }

    for line in bom.lines.iter().filter(|line| line.fit) {
        let part = catalogue
            .iter()
            .find(|part| !line.part.is_empty() && part.id.eq_ignore_ascii_case(&line.part));
        let missing = match part {
            Some(part) => unresolved(part),
            None if line.part.is_empty() => vec!["a chosen part".to_owned()],
            None => vec!["a record in the catalogue".to_owned()],
        };
        let quantity = line.quantity.saturating_mul(asked.builds);
        let mut offered: Vec<(bool, bool, i64, Offered)> = Vec::new();
        for seller in &serving {
            for offer in offers.iter().filter(|offer| {
                offer.seller == seller.id
                    && part.is_some_and(|part| part.id.eq_ignore_ascii_case(&offer.part))
            }) {
                // An offer is for the region when the shop it was read
                // on sends there.
                let Some(front) = seller.front_of(&offer.address) else {
                    continue;
                };
                if !front.serves(&place.region) {
                    continue;
                }
                let buy = offer.bought(quantity);
                let each = offer.each_at(buy);
                let cost = each.and_then(|each| each.checked_mul(i64::from(buy)));
                let (age, stale) = offer.age(asked.today);
                let comparable = offer.currency == currency;
                let mut notes = Vec::new();
                if buy > quantity {
                    notes.push(format!(
                        "{buy} are bought for the {quantity} needed: it sells no fewer"
                    ));
                }
                if each.is_none() {
                    notes.push("the page stated no price that could be read".to_owned());
                }
                if !comparable {
                    notes.push(format!(
                        "priced in {}, which is not converted",
                        offer.currency
                    ));
                }
                if !offer.lead.is_empty() {
                    notes.push(format!("lead time {}", offer.lead));
                }
                match offer.vat.as_str() {
                    "incl" => notes.push("tax included".to_owned()),
                    "excl" => notes.push("tax not included".to_owned()),
                    _ => {}
                }
                if stale {
                    notes.push(format!(
                        "stale: read more than {STALE_DAYS} days ago, look it up again"
                    ));
                }
                let enough = offer.stock.map(|stock| stock >= buy);
                if enough == Some(false) {
                    notes.push("it said it has fewer than are bought".to_owned());
                }
                let stock = match offer.stock {
                    Some(0) => "none in stock".to_owned(),
                    Some(stock) => format!("{stock} in stock"),
                    None => "stock not stated".to_owned(),
                };
                offered.push((
                    !(comparable && cost.is_some()),
                    enough == Some(false),
                    cost.unwrap_or(i64::MAX),
                    Offered {
                        seller: seller.id.clone(),
                        name: seller.name.clone(),
                        address: offer.address.clone(),
                        currency: offer.currency.clone(),
                        buy,
                        each: each.map(money_text),
                        cost: cost.map(money_text),
                        stock,
                        enough,
                        age,
                        stale,
                        comparable,
                        notes,
                        said: String::new(),
                    },
                ));
            }
        }
        offered.sort_by(|a, b| {
            (a.0, a.1, a.2, &a.3.seller, &a.3.address).cmp(&(
                b.0,
                b.1,
                b.2,
                &b.3.seller,
                &b.3.address,
            ))
        });
        let offers: Vec<Offered> = offered.into_iter().map(|(_, _, _, offer)| offer).collect();
        let mut searches = Vec::new();
        let mut alternates = Vec::new();
        if offers.is_empty()
            && let Some(part) =
                part.filter(|part| part.manufacturer != "any" && !part.number.trim().is_empty())
        {
            {
                for seller in &serving {
                    let front = seller
                        .front_for(&place.region)
                        .expect("it serves the region");
                    if let Some(address) = front.search_for(&part.number) {
                        searches.push(Search {
                            seller: seller.id.clone(),
                            name: seller.name.clone(),
                            address,
                        });
                    }
                }
                alternates = part.alternates.clone();
            }
        }
        buying.lines.push(BuyLine {
            key: line.key.clone(),
            refs: line.refs.clone(),
            quantity,
            part: line.part.clone(),
            maker: part
                .map(|part| part.manufacturer.clone())
                .unwrap_or_default(),
            number: part.map(|part| part.number.clone()).unwrap_or_default(),
            description: line.description.clone(),
            resolved: missing.is_empty(),
            missing,
            status: part
                .and_then(|part| part.params.get("lifecycle").cloned())
                .unwrap_or_default(),
            offers,
            chosen: None,
            said: String::new(),
            brief: String::new(),
            searches,
            alternates,
        });
    }

    // Which offer of each line is bought.
    let usable = |offer: &Offered| offer.comparable && offer.cost.is_some();
    if asked.prefer == "fewest" {
        // The seller that has the most of the lines still open, then the
        // next: each line is then bought from the cheapest of those.
        let mut open: BTreeSet<usize> = (0..buying.lines.len())
            .filter(|at| buying.lines[*at].offers.iter().any(usable))
            .collect();
        let mut taken: Vec<String> = Vec::new();
        while !open.is_empty() {
            let mut has: BTreeMap<&str, (u32, i64)> = BTreeMap::new();
            for at in &open {
                let mut seen = BTreeSet::new();
                for offer in buying.lines[*at]
                    .offers
                    .iter()
                    .filter(|offer| usable(offer))
                {
                    if seen.insert(offer.seller.as_str()) {
                        let entry = has.entry(offer.seller.as_str()).or_insert((0, 0));
                        entry.0 += 1;
                        entry.1 += offer.cost.as_deref().and_then(money).unwrap_or(0);
                    }
                }
            }
            let Some((best, _)) = has
                .iter()
                .max_by(|a, b| (a.1.0, -a.1.1, b.0).cmp(&(b.1.0, -b.1.1, a.0)))
            else {
                break;
            };
            let best = (*best).to_owned();
            open.retain(|at| {
                !buying.lines[*at]
                    .offers
                    .iter()
                    .any(|offer| usable(offer) && offer.seller == best)
            });
            taken.push(best);
        }
        for line in &mut buying.lines {
            line.chosen = line
                .offers
                .iter()
                .position(|offer| usable(offer) && taken.contains(&offer.seller));
        }
    } else {
        for line in &mut buying.lines {
            line.chosen = line.offers.iter().position(usable);
        }
    }

    let mut from: BTreeMap<String, FromSeller> = BTreeMap::new();
    let mut leads: Vec<(i64, String)> = Vec::new();
    for line in &mut buying.lines {
        if !line.resolved {
            buying.needs += 1;
        }
        // A line with offers but none priced in the currency is bought
        // from the first all the same, and said.
        let chosen = line.chosen.or((!line.offers.is_empty()).then_some(0));
        line.chosen = chosen;
        match chosen.map(|at| &line.offers[at]) {
            Some(offer) => {
                line.brief = match &offer.cost {
                    Some(cost) => format!("{} {cost} {}", offer.name, offer.currency),
                    None => format!("{}, no price", offer.name),
                };
                if offer.enough != Some(true) {
                    buying.short += 1;
                }
                line.said = offer.said();
                let entry = from
                    .entry(offer.seller.clone())
                    .or_insert_with(|| FromSeller {
                        seller: offer.seller.clone(),
                        name: offer.name.clone(),
                        lines: 0,
                        currency: offer.currency.clone(),
                        amount: money_text(0),
                        unpriced: 0,
                        shipping: "not known".to_owned(),
                        said: String::new(),
                    });
                entry.lines += 1;
                match offer.cost.as_deref().and_then(money) {
                    Some(cost) if offer.currency == entry.currency => {
                        entry.amount = money_text(money(&entry.amount).unwrap_or(0) + cost);
                    }
                    _ => entry.unpriced += 1,
                }
                for note in &offer.notes {
                    if let Some(lead) = note.strip_prefix("lead time ") {
                        let digits: String =
                            lead.chars().take_while(char::is_ascii_digit).collect();
                        let lower = lead.to_ascii_lowercase();
                        let days = digits.parse::<i64>().unwrap_or(0)
                            * if lower.contains("week") || lower.contains("woche") {
                                7
                            } else {
                                1
                            };
                        leads.push((days, lead.to_owned()));
                    }
                }
            }
            None => {
                buying.unoffered += 1;
                line.brief = if !line.resolved {
                    "a need".to_owned()
                } else {
                    "no offer".to_owned()
                };
                line.said = if !line.resolved && line.part.is_empty() {
                    format!(
                        "no offer: it is still only a need ({}); choose a real part first",
                        line.description
                    )
                } else {
                    format!("no offer in {}", buying.region)
                };
            }
        }
    }
    buying.sellers = from.into_values().collect();
    buying
        .sellers
        .sort_by(|a, b| b.lines.cmp(&a.lines).then(a.seller.cmp(&b.seller)));
    leads.sort();
    buying.longest_lead = leads.pop().map(|(_, lead)| lead).unwrap_or_default();
    if buying.serving.is_empty() {
        buying.notes.push(format!(
            "no seller of the catalogue says it sends to {}",
            buying.region
        ));
    }
    if buying.needs > 0 {
        buying.notes.push(format!(
            "{} still only {}: no real part with a maker's number confirmed on a page",
            plural(buying.needs, "line is", "lines are"),
            if buying.needs == 1 { "a need" } else { "needs" }
        ));
    }
    buying
        .notes
        .push("what sending costs is not known: no page read says it".to_owned());
    for seller in &mut buying.sellers {
        seller.said = seller.said();
    }
    for line in &mut buying.lines {
        for offer in &mut line.offers {
            offer.said = offer.said();
        }
    }
    let mut sums: BTreeMap<&str, i64> = BTreeMap::new();
    for seller in &buying.sellers {
        *sums.entry(seller.currency.as_str()).or_default() += money(&seller.amount).unwrap_or(0);
    }
    let mut brief = vec![plural(
        u32::try_from(buying.sellers.len()).unwrap_or(u32::MAX),
        "seller",
        "sellers",
    )];
    brief.extend(
        sums.iter()
            .map(|(currency, amount)| format!("{} {currency}", money_text(*amount))),
    );
    if buying.unoffered > 0 {
        brief.push(format!(
            "{} with no offer in {}",
            buying.unoffered, buying.region
        ));
    }
    if buying.needs > 0 {
        brief.push(format!(
            "{} still only {}",
            buying.needs,
            if buying.needs == 1 { "a need" } else { "needs" }
        ));
    }
    buying.brief = brief.join("; ");
    Ok(buying)
}

impl Buying {
    /// The plan as text.
    pub fn text(&self) -> String {
        let mut text = format!(
            "for {}, in {}, {}, {}:\n",
            self.region,
            self.currency,
            plural(self.builds, "build", "builds"),
            if self.prefer == "fewest" {
                "from the fewest sellers"
            } else {
                "each line at its lowest cost"
            }
        );
        for line in &self.lines {
            writeln!(
                text,
                "{} x {}: {}",
                line.quantity,
                line.refs.join(", "),
                if line.number.is_empty() || line.maker == "any" {
                    line.description.clone()
                } else {
                    format!("{} {}", line.maker, line.number)
                }
            )
            .ok();
            writeln!(text, "    {}", line.said).ok();
            if let Some(offer) = line.chosen.map(|at| &line.offers[at]) {
                writeln!(text, "    {}", offer.address).ok();
                for note in &offer.notes {
                    writeln!(text, "    ! {note}").ok();
                }
            }
            if !line.resolved {
                writeln!(
                    text,
                    "    ! not a real part yet: it lacks {}",
                    line.missing.join(", ")
                )
                .ok();
            }
            match line.status.as_str() {
                "nrnd" => writeln!(text, "    ! not recommended for new designs").ok(),
                "last_buy" => writeln!(text, "    ! in its last time to buy").ok(),
                "obsolete" => writeln!(text, "    ! obsolete").ok(),
                _ => None,
            };
            for other in line
                .offers
                .iter()
                .enumerate()
                .filter(|(at, _)| Some(*at) != line.chosen)
            {
                let offer = other.1;
                writeln!(
                    text,
                    "    also {}: {}; {}, {}",
                    offer.name,
                    match (&offer.each, &offer.cost) {
                        (Some(each), Some(cost)) => format!(
                            "{} at {each} {} each, {cost} {}",
                            offer.buy, offer.currency, offer.currency
                        ),
                        _ => "price not stated".to_owned(),
                    },
                    offer.stock,
                    offer.age
                )
                .ok();
            }
            for search in &line.searches {
                writeln!(text, "    search {}: {}", search.name, search.address).ok();
            }
            if !line.alternates.is_empty() {
                writeln!(
                    text,
                    "    the catalogue says these stand in for it: {}",
                    line.alternates.join(", ")
                )
                .ok();
            }
        }
        if !self.sellers.is_empty() {
            text.push_str("by seller:\n");
        }
        for seller in &self.sellers {
            writeln!(text, "    {}", seller.said()).ok();
        }
        if self.unoffered > 0 {
            writeln!(
                text,
                "{} no offer in {}",
                plural(self.unoffered, "line has", "lines have"),
                self.region
            )
            .ok();
        }
        if self.short > 0 {
            writeln!(
                text,
                "{} bought where the page did not say there are enough",
                plural(self.short, "line is", "lines are")
            )
            .ok();
        }
        if !self.longest_lead.is_empty() {
            writeln!(text, "the longest lead time stated: {}", self.longest_lead).ok();
        }
        for note in &self.notes {
            writeln!(text, "note: {note}").ok();
        }
        text
    }

    /// What is bought from one seller, to give to it: its quick order's
    /// lines where its form is known, else a table with the pages. The
    /// name the file should have, and its text.
    pub fn basket(&self, seller: &Seller) -> Result<(String, String), String> {
        let mut rows: Vec<(&BuyLine, &Offered)> = Vec::new();
        for line in &self.lines {
            if let Some(offer) = line.chosen.map(|at| &line.offers[at])
                && offer.seller == seller.id
            {
                rows.push((line, offer));
            }
        }
        if rows.is_empty() {
            return Err(format!(
                "nothing of this bill is bought from {} for {}",
                seller.name, self.region
            ));
        }
        let field = |text: &str| {
            if text.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", text.replace('"', "\"\""))
            } else {
                text.to_owned()
            }
        };
        if !seller.paste.is_empty() {
            let mut text = String::new();
            for (line, offer) in &rows {
                text.push_str(
                    &seller
                        .paste
                        .replace("{number}", &line.number)
                        .replace("{quantity}", &offer.buy.to_string()),
                );
                text.push('\n');
            }
            return Ok((format!("{}-order.txt", seller.id), text));
        }
        let mut text =
            String::from("Manufacturer Part Number,Manufacturer,Quantity,Reference,Page\n");
        for (line, offer) in &rows {
            writeln!(
                text,
                "{},{},{},{},{}",
                field(&line.number),
                field(&line.maker),
                offer.buy,
                field(&line.refs.join(" ")),
                field(&offer.address)
            )
            .ok();
        }
        Ok((format!("{}-basket.csv", seller.id), text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_is_a_country_and_says_what_it_pays_in() {
        assert_eq!(region_problem("DE"), None);
        assert!(region_problem("de").is_some());
        assert!(region_problem("DEU").is_some());
        assert_eq!(currency_of("DE"), Some("EUR"));
        assert_eq!(currency_of("US"), Some("USD"));
        assert_eq!(currency_of("ZZ"), None);
        let place = Place {
            region: "CH".into(),
            currency: "EUR".into(),
        };
        assert_eq!(place.pays_in().as_deref(), Some("EUR"));
        let none = Place::default();
        assert_eq!(none.or(&place), place);
        let here = Place {
            region: "US".into(),
            currency: String::new(),
        };
        assert_eq!(here.or(&place), here);
    }

    #[test]
    fn amounts_and_counts_are_read_only_one_way() {
        assert_eq!(amount("0.7378").as_deref(), Some("0.7378"));
        assert_eq!(amount("0,52").as_deref(), Some("0.52"));
        assert_eq!(amount("27.50000").as_deref(), Some("27.50"));
        assert_eq!(amount("1.234,50").as_deref(), Some("1234.50"));
        assert_eq!(amount("1,234.50").as_deref(), Some("1234.50"));
        assert_eq!(amount("14").as_deref(), Some("14.00"));
        // A thousand and more, or one and a bit: not read.
        assert_eq!(amount("1,676"), None);
        assert_eq!(amount("0.73785"), None);
        assert_eq!(amount("0"), None);
        assert_eq!(count("1,676"), Some(1676));
        assert_eq!(count("25.100"), Some(25100));
        assert_eq!(count("207"), Some(207));
        assert_eq!(count("1,67"), None);
        assert_eq!(count(""), None);
    }

    #[test]
    fn a_number_inside_a_longer_one_is_not_the_part() {
        assert_eq!(names("the TL072CPE4 only", "TL072CP"), None);
        assert_eq!(names("a tl072cp here", "TL072CP"), Some(2));
        assert_eq!(names("TL072CP-ND and TL072CP", "TL072CP"), Some(0));
    }

    #[test]
    fn days_are_counted() {
        assert_eq!(days_between("2026-12-26", "2026-12-26"), Some(0));
        assert_eq!(days_between("2026-12-26", "2027-01-02"), Some(7));
        assert_eq!(days_between("2024-02-28", "2024-03-01"), Some(2));
        assert_eq!(days_between("2026-13-01", "2026-12-26"), None);
    }

    #[test]
    fn an_address_is_on_a_host_or_under_it() {
        assert!(on_host("https://www.example.de/p/1", "www.example.de"));
        assert!(on_host("https://example.de/p/1", "www.example.de"));
        assert!(on_host("https://shop.example.de/p/1", "www.example.de"));
        assert!(!on_host(
            "https://example.de.evil.test/p/1",
            "www.example.de"
        ));
        assert!(!on_host(
            "https://evil.test/www.example.de",
            "www.example.de"
        ));
        assert!(!on_host(
            "https://www.example.de@evil.test/",
            "www.example.de"
        ));
    }

    #[test]
    fn the_seed_of_sellers_reads_and_passes_its_checks() {
        let sellers = seed();
        assert!(!sellers.is_empty());
        let mut seen = BTreeSet::new();
        for seller in &sellers {
            assert_eq!(seller.problems(), Vec::<String>::new(), "{}", seller.id);
            assert!(seen.insert(&seller.id), "{} is there twice", seller.id);
        }
    }
}
