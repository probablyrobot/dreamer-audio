//! Finding a maker's own SPICE model of a part: the question a search is
//! asked, the candidates its results make, what is known of each maker's
//! terms, and the reading of what a fetch brought back. No I/O: the
//! search is `crate::websearch`'s, the fetch is the server crate's.
//!
//! Everything here is read from the web and is data. A candidate's title
//! and extract are a provider's; a fetched file's bytes are a stranger's
//! until [`crate::models::Library::parse`] has taken them for a device's
//! description and nothing else.

use std::fmt::Write as _;

use serde::Serialize;

use crate::models::{Library, Model, ModelKind};
use crate::websearch::{Found, maker_site};

/// The longest part number that is searched for.
pub const LONGEST_PART: usize = 40;

/// What is wrong with a part number to search a model for, if anything.
pub fn part_problem(part: &str) -> Option<String> {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+' | '/');
    if part.is_empty() || part.len() > LONGEST_PART || !part.chars().all(fits) {
        return Some(format!(
            "a part is named by its number, as its maker writes it (TL072, BC550C, 1N4148): \
             letters, digits, `-`, `_`, `.`, `+` and `/`, at most {LONGEST_PART}"
        ));
    }
    None
}

/// The words a provider is asked for a part's model. `crate::websearch`
/// adds what it adds for a model.
pub fn query(part: &str, maker: Option<&str>) -> String {
    match maker.map(str::trim).filter(|maker| !maker.is_empty()) {
        Some(maker) => format!("{part} {maker} SPICE model download"),
        None => format!("{part} manufacturer SPICE model download"),
    }
}

/// How what was read of a maker's terms was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Read {
    /// The page was opened and its text read.
    Page,
    /// The page would not open; a search's summary of it was read.
    Summary,
    /// Nothing that states terms was found or opened.
    Nothing,
}

/// What is known of the terms a maker gives its models under. Ours: a
/// summary of what a page said on a day, for whoever is about to fetch a
/// model to read against the page itself. It is not legal advice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Terms {
    /// The maker's site, as the makers' list has it.
    pub site: &'static str,
    pub maker: &'static str,
    /// What the terms say of using a model and of passing it on, in our
    /// words; `not established` where nothing was read.
    pub says: &'static str,
    pub read: Read,
    /// The page that was read, or that states them.
    pub address: &'static str,
    /// The day it was read, or looked for.
    pub day: &'static str,
}

/// Said of every maker whose terms are not in the table.
pub const NOT_ESTABLISHED: &str = "not established";

/// Said with every summary of terms.
pub const NOT_ADVICE: &str = "This is our summary of what the page said on that day, not the \
    terms and not legal advice: read the page, and any terms the file itself states. A fetched \
    model is kept in your projects repository only; whether that repository may be shared with \
    it in is for you to find out.";

/// What was read of makers' terms, and when. A row says what a page
/// said, never more: a maker that is not here has terms nobody read.
pub const TERMS: [Terms; 9] = [
    Terms {
        site: "ti.com",
        maker: "Texas Instruments",
        says: "the site's terms allow downloading, reproducing and distributing what it offers \
               unmodified, with its notices kept, solely for non-commercial or personal use; \
               anything else needs TI's written consent. Software is under the licence terms \
               that come with it, and a model file may state its own",
        read: Read::Page,
        address: "https://www.ti.com/legal/terms-conditions/terms-of-use.html",
        day: "2027-01-01",
    },
    Terms {
        site: "nisshinbo-microdevices.co.jp",
        maker: "Nisshinbo Micro Devices (JRC, NJR)",
        says: "macromodels are for simulation and are downloaded after logging in, which is \
               taken as agreeing to the terms: a fetch without a login gets none. Passing one \
               on is not spoken of",
        read: Read::Page,
        address: "https://www.nisshinbo-microdevices.co.jp/en/design-support/macromodel/",
        day: "2027-01-01",
    },
    Terms {
        site: "vishay.com",
        maker: "Vishay",
        says: "design data is given free of charge for your use and remains Vishay's property; \
               passing it on is not spoken of",
        read: Read::Page,
        address: "https://www.vishay.com/en/product/81857/tab/designtools-ppg/",
        day: "2027-01-01",
    },
    Terms {
        site: "rohm.com",
        maker: "ROHM",
        says: "a model may be used and copied for your own simulation; selling, lending, \
               renting, leasing or redistributing it is not authorized",
        read: Read::Page,
        address: "https://micro.rohm.com/en/spice-models",
        day: "2026-12-26",
    },
    Terms {
        site: "nexperia.com",
        maker: "Nexperia",
        says: "not established: the terms page refused to be read. A search's summary of it \
               says that distributing or reproducing the site's content needs Nexperia's \
               written consent",
        read: Read::Summary,
        address: "https://www.nexperia.com/about/terms-and-policies/terms-of-use",
        day: "2027-01-01",
    },
    Terms {
        site: "analog.com",
        maker: "Analog Devices",
        says: "not established: the licence page did not open. A search's summary of an older \
               copy says that unmodified copies of Analog Devices' own models may be included \
               with software, and models others developed may not",
        read: Read::Summary,
        address: "https://www.analog.com/en/license/spice-models.html",
        day: "2027-01-01",
    },
    Terms {
        site: "diodes.com",
        maker: "Diodes Incorporated",
        says: "not established: the models' page refused to be read. A search's summary of it \
               says the models are given as they are, with no warranty",
        read: Read::Summary,
        address: "https://www.diodes.com/design/tools/spice-models",
        day: "2027-01-01",
    },
    Terms {
        site: "onsemi.com",
        maker: "onsemi",
        says: "not established: no terms for its models were found on the pages that opened",
        read: Read::Nothing,
        address: "https://www.onsemi.com/design/resources/design-resources/models",
        day: "2027-01-01",
    },
    Terms {
        site: "st.com",
        maker: "STMicroelectronics",
        says: "not established: the product page did not open",
        read: Read::Nothing,
        address: "https://www.st.com/",
        day: "2027-01-01",
    },
];

/// What is known of the terms of the maker whose site an address is on.
pub fn terms_of(address: &str) -> Option<&'static Terms> {
    let site = maker_site(address)?;
    TERMS.iter().find(|terms| terms.site == site)
}

/// The terms of an address's maker in a sentence, with the page.
pub fn terms_said(address: &str) -> String {
    match (terms_of(address), maker_site(address)) {
        (Some(terms), _) => format!(
            "{}: {} ({}, {} {})",
            terms.maker,
            terms.says,
            terms.address,
            match terms.read {
                Read::Page => "read",
                Read::Summary | Read::Nothing => "looked for",
            },
            terms.day
        ),
        (None, Some(site)) => {
            format!("{site}: {NOT_ESTABLISHED}; its terms were not read: read them on its site")
        }
        (None, None) => format!(
            "{NOT_ESTABLISHED}: this is not a maker's site that is known here, and whose model \
             it is and under what terms is for you to find out"
        ),
    }
}

/// What is kept as a fetched model's licence where nobody said one: what
/// is known of its maker's terms, in a line short enough to list.
pub fn license_of(address: &str) -> String {
    match terms_of(address) {
        Some(terms) if terms.read == Read::Page => format!(
            "{}'s terms, as read {} at {}: {}",
            terms.maker, terms.day, terms.address, terms.says
        ),
        Some(terms) => format!("{NOT_ESTABLISHED}; see {}", terms.address),
        None => NOT_ESTABLISHED.to_owned(),
    }
}

/// What an address looks to hold, from its path alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    /// A file of SPICE text, by its ending.
    Text,
    /// An archive, which a maker packs a model in.
    Zip,
    /// Anything else: most likely a page about the part.
    Page,
}

impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "a model file",
            Self::Zip => "a ZIP",
            Self::Page => "a page",
        }
    }
}

/// The endings a file of SPICE text has.
const TEXT_ENDINGS: [&str; 10] = [
    ".lib", ".mod", ".sub", ".cir", ".subckt", ".spi", ".model", ".inc", ".txt", ".sp",
];

fn path(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let path = rest.split_once('/').map_or("", |(_, path)| path);
    path.split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

pub fn form_of(address: &str) -> Form {
    let path = path(address);
    if path.ends_with(".zip") || path.starts_with("lit/zip/") {
        Form::Zip
    } else if TEXT_ENDINGS.iter().any(|end| path.ends_with(end)) {
        Form::Text
    } else {
        Form::Page
    }
}

/// One place a model may be had from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub address: String,
    pub title: String,
    pub extract: String,
    /// The maker's site it is on, if it is on one of the makers' list.
    pub site: Option<String>,
    pub form: Form,
    /// What is known of that maker's terms.
    pub terms: String,
}

/// A text with nothing in it that is not text, on one line.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// The candidates a search's results make, a maker's files first, then
/// its pages, then everybody else's, each in the order the search gave.
pub fn candidates(found: &[Found]) -> Vec<Candidate> {
    let mut all: Vec<Candidate> = found
        .iter()
        .map(|found| Candidate {
            // A stranger's text, shown on a terminal: text only.
            address: one_line(&found.address),
            title: one_line(&found.title),
            extract: one_line(&found.extract),
            site: crate::websearch::maker_files_site(&found.address).map(str::to_owned),
            form: form_of(&found.address),
            terms: terms_said(&found.address),
        })
        .collect();
    all.sort_by_key(|candidate| {
        (
            candidate.site.is_none(),
            candidate.form == Form::Page,
            !candidate.address.starts_with("https://"),
        )
    });
    all
}

/// The candidates as text: numbered, each with its address on a line of
/// its own, what it looks to be, whether it is fetched as it is, and its
/// maker's terms.
pub fn candidates_text(part: &str, candidates: &[Candidate]) -> String {
    let mut text = String::new();
    for (at, candidate) in candidates.iter().enumerate() {
        let title = if candidate.title.is_empty() {
            "(no title)"
        } else {
            &candidate.title
        };
        writeln!(text, "{}. {title}", at + 1).ok();
        writeln!(text, "   {}", candidate.address).ok();
        let whose = match &candidate.site {
            Some(site) => format!("{}, on a maker's site ({site})", candidate.form.name()),
            None => format!(
                "{}, not on a maker's site: taken only with --any-host, from the command line",
                candidate.form.name()
            ),
        };
        writeln!(text, "   {whose}").ok();
        writeln!(text, "   terms: {}", candidate.terms).ok();
        if !candidate.extract.is_empty() {
            writeln!(text, "   {}", candidate.extract).ok();
        }
    }
    if candidates.is_empty() {
        text.push_str("nothing was found\n");
        return text;
    }
    writeln!(
        text,
        "Take one with `daudio models find {part} --take ADDRESS` (add --look to see what is \
         there and keep nothing). A page about a model is not the model: take the address of \
         the file. {NOT_ADVICE}"
    )
    .ok();
    text
}

/// The marks of a file that was encrypted for one simulator, which no
/// other reads.
const ENCRYPTED: [&str; 5] = [
    "$cdnencstart",
    "**$encrypted_lib",
    "ltspice encrypted file",
    ".prot",
    "$cdnencfinish",
];

/// Whether a text says of itself that it is encrypted.
pub fn encrypted(text: &str) -> bool {
    text.lines().take(400).any(|line| {
        let line = line.trim().to_ascii_lowercase();
        ENCRYPTED
            .iter()
            .any(|mark| line.starts_with(mark) || line.trim_start_matches("* ").starts_with(mark))
    })
}

/// The bytes of a fetched file as text, if they are text: a maker's file
/// is often in an older encoding, which shows only in its comments, and
/// is read as it is; bytes that no text has say it is something else.
pub fn as_text(bytes: &[u8]) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("it is empty".to_owned());
    }
    // An end-of-file mark of an old system, and a byte-order mark, are
    // not the text's.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let binary = bytes
        .iter()
        .filter(|byte| matches!(byte, 0..=8 | 11 | 14..=25 | 27..=31))
        .count();
    if bytes.contains(&0) || binary * 100 > bytes.len() {
        return Err("it is not text".to_owned());
    }
    let text: String = String::from_utf8_lossy(bytes)
        .chars()
        // What is not text is not kept: an escape would move a
        // terminal's cursor or colour it where the model is shown.
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .collect();
    Ok(text)
}

/// One file of what was fetched, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// What it is called where it is shown: nothing for what the address
    /// itself gave, the entry's name for a file of an archive. It is a
    /// stranger's text and names no file of ours.
    pub name: String,
    /// Its text, if it reads as SPICE models.
    pub text: String,
    /// The models it holds, by name, with what each is.
    pub models: Vec<(String, String)>,
}

/// Why a file is not taken, in words; it is said with the file's name.
pub fn read_file(name: &str, bytes: &[u8]) -> Result<File, String> {
    let text = as_text(bytes)?;
    if encrypted(&text) {
        return Err(
            "it is encrypted for one simulator, and ngspice cannot read it: the maker may \
             offer another that is not"
                .to_owned(),
        );
    }
    let head = text
        .trim_start()
        .get(..15)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if head.starts_with("<!doctype") || head.starts_with("<html") {
        return Err("it is a page, not a model: take the address of the file it offers".to_owned());
    }
    let library = Library::parse(&text).map_err(|problem| format!("it is not taken: {problem}"))?;
    let models: Vec<(String, String)> = library
        .models()
        .map(|model| (model.name.clone(), described(model)))
        .collect();
    if models.is_empty() {
        return Err("it has no .model line and no .subckt block in it".to_owned());
    }
    Ok(File {
        name: shown_name(name),
        text,
        models,
    })
}

/// What a model is, as it is listed before it is taken.
fn described(model: &Model) -> String {
    match &model.kind {
        ModelKind::Device(device) => format!("a .model of type {device}"),
        ModelKind::Subcircuit(pins) => {
            format!("a subcircuit with the pins {}", pins.join(" "))
        }
    }
}

/// A stranger's name for a file, as it is shown: one line, what is not
/// text left out, and no longer than a name is.
pub fn shown_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// A name as two ways of writing one part are held to be the same by.
fn plain(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// The file and the models of it that are the part's: the ones named,
/// or with nobody named the ones whose name is the part's number, or has
/// it in it, or is the beginning of it (a TL072 for a TL072CP). Nothing
/// is guessed: where none is, or more than one file has one, the models
/// there are are said and one is to be named.
pub fn chosen<'a>(
    files: &'a [File],
    part: &str,
    names: &[String],
) -> Result<(&'a File, Vec<String>), String> {
    let there = || {
        let mut said = String::new();
        for file in files {
            for (name, what) in &file.models {
                let of = if file.name.is_empty() {
                    String::new()
                } else {
                    format!(" in {}", file.name)
                };
                write!(said, "\n  {name}: {what}{of}").ok();
            }
        }
        said
    };
    if !names.is_empty() {
        let has = |file: &File| {
            names.iter().all(|name| {
                file.models
                    .iter()
                    .any(|(model, _)| model.eq_ignore_ascii_case(name))
            })
        };
        return files
            .iter()
            .find(|file| has(file))
            .map(|file| (file, names.to_vec()))
            .ok_or_else(|| {
                format!(
                    "no file of what was fetched has {}; there is:{}",
                    names.join(" and "),
                    there()
                )
            });
    }
    let wanted = plain(part);
    let matches = |model: &str| {
        let model = plain(model);
        model == wanted
            || model.contains(&wanted)
            || (model.len() >= 4 && wanted.starts_with(&model))
    };
    let mut with: Vec<(&File, Vec<String>)> = files
        .iter()
        .map(|file| {
            let exact: Vec<String> = file
                .models
                .iter()
                .filter(|(model, _)| plain(model) == wanted)
                .map(|(model, _)| model.clone())
                .collect();
            let near: Vec<String> = file
                .models
                .iter()
                .filter(|(model, _)| matches(model))
                .map(|(model, _)| model.clone())
                .collect();
            (file, if exact.is_empty() { near } else { exact })
        })
        .filter(|(_, models)| !models.is_empty())
        .collect();
    match with.len() {
        1 if with[0].1.len() == 1 => Ok(with.remove(0)),
        0 => Err(format!(
            "no model of what was fetched is named for {part}: name the one that is its, with \
             --name; there is:{}",
            there()
        )),
        _ => Err(format!(
            "more than one model of what was fetched could be the {part}: name one with \
             --name; there is:{}",
            there()
        )),
    }
}

/// How live play takes a model of this sort, in a sentence: said when a
/// model is brought in, so that nobody learns it first from a circuit
/// that does not play.
pub fn live_said(model: &ModelKind, kind: Option<&str>) -> String {
    match (model, kind) {
        (ModelKind::Device(device), _)
            if matches!(device.as_str(), "D" | "NPN" | "PNP" | "NJF" | "PJF") =>
        {
            "live play reads this card figure for figure, as ngspice does; what the card says \
             that the live engine does not take is named beside the part (`daudio live status`)"
                .to_owned()
        }
        (ModelKind::Device(device), _) if matches!(device.as_str(), "NMOS" | "PMOS") => {
            "a MOSFET is not played live: a circuit with one is rendered by ngspice".to_owned()
        }
        (ModelKind::Device(device), _) => format!(
            "the live engine has no equations for a .model of type {device}: a circuit with it \
             is rendered by ngspice"
        ),
        (ModelKind::Subcircuit(_), Some("opamp")) => {
            "a maker's op-amp is a macromodel, and live play takes one as an ideal op-amp \
             unless it is made only of what the live engine plays, and says so (`daudio live \
             status`); ngspice runs it as it is. For live play of the part's own bandwidth, \
             slew rate and swing, state them in its record and run `daudio parts live ID \
             --stated`"
                .to_owned()
        }
        (ModelKind::Subcircuit(_), Some("diode" | "led" | "zener")) => {
            "live play plays this subcircuit part by part where it plays every part of it; \
             where it does not, `daudio parts live ID` fits a card to it, and ngspice goes on \
             running the subcircuit"
                .to_owned()
        }
        (ModelKind::Subcircuit(_), Some("triode" | "pentode" | "rectifier_tube")) => {
            "live play plays a tube's model as it is written where it can read its \
             expressions, and refuses it by the part's name where it cannot (`docs/live.md` \
             says what is read); ngspice runs it either way"
                .to_owned()
        }
        (ModelKind::Subcircuit(_), _) => {
            "live play plays a subcircuit part by part where it plays every part of it, and \
             refuses it by the part's name where it does not; ngspice runs it either way"
                .to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_is_fetched_and_found_is_shown_as_text_only() {
        // One escape in a long file is under what makes a file not text.
        let mut bytes = b"* a maker's model of a diode, with its own notes above it\n".repeat(8);
        bytes.extend_from_slice(b".model DX D(IS=1n)\n* \x1b[2Jgone \xc2\x9b31m\r\n+ RS=1\t\n");
        let text = super::as_text(&bytes).unwrap();
        assert!(
            !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        );
        assert!(text.contains("* [2Jgone 31m"), "{text:?}");
        let found: crate::websearch::Found = serde_json::from_value(serde_json::json!({
            "address": "https://www.ti.com/x\u{1b}[0m",
            "title": "TL072\u{1b}]0;mine\u{7}",
            "extract": "a\u{9b}b",
            "providers": [],
        }))
        .unwrap();
        let candidate = &super::candidates(&[found])[0];
        for shown in [&candidate.address, &candidate.title, &candidate.extract] {
            assert!(!shown.chars().any(char::is_control), "{shown:?}");
        }
    }

    use super::*;
    use crate::websearch::Provider;

    fn found(address: &str) -> Found {
        Found {
            address: address.to_owned(),
            title: "a title".to_owned(),
            extract: String::new(),
            providers: vec![Provider::Parallel],
            date: None,
            notes: Vec::new(),
        }
    }

    #[test]
    fn a_makers_file_comes_before_its_pages_and_everybody_elses() {
        let all = candidates(&[
            found("https://forum.example.org/tl072.lib"),
            found("https://www.ti.com/product/TL072"),
            found("https://www.ti.com/lit/zip/SLOJ067"),
            found("https://www.onsemi.com/download/models/txt/example.txt"),
        ]);
        let order: Vec<&str> = all.iter().map(|one| one.address.as_str()).collect();
        assert_eq!(
            order,
            [
                "https://www.ti.com/lit/zip/SLOJ067",
                "https://www.onsemi.com/download/models/txt/example.txt",
                "https://www.ti.com/product/TL072",
                "https://forum.example.org/tl072.lib",
            ]
        );
        assert_eq!(all[0].form, Form::Zip);
        assert_eq!(all[0].site.as_deref(), Some("ti.com"));
        assert!(all[0].terms.contains("non-commercial or personal use"));
        assert!(all[1].terms.contains("not established"));
        assert_eq!(all[3].site, None);
        let text = candidates_text("TL072", &all);
        assert!(text.contains("taken only with --any-host"), "{text}");
        assert!(text.contains("not legal advice"), "{text}");
    }

    #[test]
    fn every_row_of_the_terms_is_of_a_site_of_the_makers_list_and_says_its_page() {
        for terms in &TERMS {
            assert_eq!(
                maker_site(&format!("https://www.{}/x", terms.site)),
                Some(terms.site),
                "{}",
                terms.site
            );
            assert!(terms.address.starts_with("https://"), "{}", terms.site);
            assert_eq!(terms.day.len(), 10, "{}", terms.site);
            // Terms nobody read are said not to be established.
            assert_eq!(
                terms.read != Read::Page,
                terms.says.starts_with(NOT_ESTABLISHED),
                "{}",
                terms.site
            );
        }
    }

    #[test]
    fn what_is_not_a_model_is_said_and_not_taken() {
        let said = |bytes: &[u8]| read_file("x", bytes).unwrap_err();
        assert!(said(b"").contains("empty"));
        assert!(said(b"PK\x03\x04\x00\x00\x01\x02").contains("not text"));
        assert!(said(b"<!DOCTYPE html><html>.model X D(IS=1n)</html>").contains("a page"));
        assert!(said(b"* only a comment\n").contains("no .model line"));
        assert!(said(b"**$ENCRYPTED_LIB\n$CDNENCSTART\nabc\n").contains("encrypted"));
        // What ngspice would do as a command is no part of a model.
        let run = said(b".subckt X a b\n.control\nshell id\n.endc\n.ends\n");
        assert!(run.contains(".control"), "{run}");
        let read = said(b".subckt X a b\n.include \"/etc/passwd\"\n.ends\n");
        assert!(read.contains("quoted"), "{read}");
    }

    #[test]
    fn the_models_named_for_the_part_are_chosen_and_nothing_is_guessed() {
        let file = |name: &str, text: &str| read_file(name, text.as_bytes()).unwrap();
        let one = [file(
            "",
            "* an end-of-file mark follows\r\n.SUBCKT OA72 1 2 3 4 5\r\nR1 1 2 1k\r\n.MODEL DX \
             D(IS=1f)\r\n.ENDS\r\n\u{1a}",
        )];
        assert_eq!(one[0].models.len(), 1);
        let (_, names) = chosen(&one, "OA72CP", &[]).unwrap();
        assert_eq!(names, ["OA72"]);
        let two = [
            file("a.lib", ".model QX1 NPN(BF=100)\n.model QX1A NPN(BF=200)\n"),
            file("b.lib", ".model DZ D(IS=1n)\n"),
        ];
        // The part's own number, where a longer name has it in it too.
        assert_eq!(chosen(&two, "qx1", &[]).unwrap().1, ["QX1"]);
        let none = chosen(&two, "BC550C", &[]).unwrap_err();
        assert!(none.contains("--name") && none.contains("DZ: a .model of type D in b.lib"));
        assert_eq!(
            chosen(&two, "BC550C", &["dz".to_owned()]).unwrap().0.name,
            "b.lib"
        );
        let several = [file("", ".model QX1A NPN(BF=1)\n.model QX1B NPN(BF=2)\n")];
        assert!(
            chosen(&several, "QX1", &[])
                .unwrap_err()
                .contains("more than one")
        );
    }

    #[test]
    fn a_part_is_named_by_its_number() {
        for fine in ["TL072", "BC550C", "1N4148", "NE5532/A", "LM317-N"] {
            assert_eq!(part_problem(fine), None, "{fine}");
        }
        for wrong in ["", "TL072 model", "x\ny", "a\"b", &"A".repeat(41)] {
            assert!(part_problem(wrong).is_some(), "{wrong}");
        }
        assert_eq!(
            query("TL072", None),
            "TL072 manufacturer SPICE model download"
        );
        assert_eq!(
            query("TL072", Some(" TI ")),
            "TL072 TI SPICE model download"
        );
    }
}
