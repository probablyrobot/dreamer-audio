//! References: where a part's ratings, a model or a circuit came from.
//!
//! A reference is an address on the web with what it is, when it was
//! fetched, a hash of what was fetched and what was taken from it. The
//! workbench fetches nothing: whoever read the page records it.
//!
//! A part's references are rows of the database; a project's are a file
//! in its folder, so that they go where the project goes. Here are the
//! record, its checks and that file's form. Nothing here reads or writes.

use serde::{Deserialize, Serialize};

use crate::netlist::hash_of;
use crate::parts::{LONGEST_TEXT, id_problem, is_address};

/// The file of a project's references, in its folder.
pub const FILE: &str = "refs.json";
/// Where what was fetched is kept, beside that file or at the root of
/// the projects repository.
pub const DIRECTORY: &str = "refs";

/// What a reference is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// A maker's sheet for a part.
    #[default]
    Datasheet,
    /// A SPICE model.
    Model,
    /// A drawing of a circuit.
    Schematic,
    /// Anything else to read: an article, an application note, a thread.
    Article,
}

impl What {
    pub const ALL: [Self; 4] = [Self::Datasheet, Self::Model, Self::Schematic, Self::Article];

    pub fn name(self) -> &'static str {
        match self {
            Self::Datasheet => "datasheet",
            Self::Model => "model",
            Self::Schematic => "schematic",
            Self::Article => "article",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|what| what.name() == name)
    }
}

/// Where what was fetched is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kept {
    /// Nowhere here: only its address and, if it was given, its hash.
    #[default]
    Nowhere,
    /// In the database, as text.
    Database,
    /// In a file of `refs/`.
    File,
}

impl Kept {
    pub fn name(self) -> &'static str {
        match self {
            Self::Nowhere => "nowhere",
            Self::Database => "database",
            Self::File => "file",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        [Self::Nowhere, Self::Database, Self::File]
            .into_iter()
            .find(|kept| kept.name() == name)
    }
}

/// One reference.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    /// Made from the address: the same address is the same reference.
    pub id: String,
    pub what: What,
    pub address: String,
    pub title: String,
    /// The day it was fetched.
    pub fetched: String,
    /// SHA-256 of what was fetched, in hexadecimal; empty if nothing was
    /// given to hash.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hash: String,
    /// How many bytes that was.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub size: u64,
    #[serde(default, skip_serializing_if = "is_nowhere")]
    pub kept: Kept,
    /// The file's name in `refs/`, when it is kept in one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// What was taken from it: "ratings and pinout", "the model's text".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub taken: String,
    /// The part it is about; empty for a project's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub part: String,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde gives a reference")]
fn is_zero(size: &u64) -> bool {
    *size == 0
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde gives a reference")]
fn is_nowhere(kept: &Kept) -> bool {
    *kept == Kept::Nowhere
}

/// The id of the reference to an address: ten hexadecimal digits.
pub fn id_of(address: &str) -> String {
    hash_of(address)[..10].to_owned()
}

/// Whether this is a day as it is written here: 2027-01-31.
pub fn is_day(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 10
        && bytes.iter().enumerate().all(|(at, byte)| match at {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
        && (1..=12).contains(&text[5..7].parse::<u8>().unwrap_or(0))
        && (1..=31).contains(&text[8..10].parse::<u8>().unwrap_or(0))
}

fn one_line(what: &str, text: &str) -> Option<String> {
    if text.chars().any(char::is_control) {
        return Some(format!("{what} is one line of text"));
    }
    (text.chars().count() > LONGEST_TEXT)
        .then(|| format!("{what} is at most {LONGEST_TEXT} characters"))
}

/// Whether this names a file that came from this computer and has no
/// address on the web: `file:overdrive.cir`. It is never a link.
pub fn is_local(address: &str) -> bool {
    address.strip_prefix("file:").is_some_and(|name| {
        !name.is_empty()
            && name.len() <= 100
            && !name.starts_with('.')
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    })
}

impl Reference {
    /// Everything about the record that cannot be kept, in words.
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        if !is_address(&self.address) && !is_local(&self.address) {
            found.push(
                "a reference's address begins http:// or https:// and has no spaces: it is \
                 where the thing was fetched from; a file that came from this computer and \
                 has no address is file:NAME"
                    .to_owned(),
            );
        } else if self.id != id_of(&self.address) {
            found.push("the reference's id is not the one its address gives".to_owned());
        }
        if self.title.trim().is_empty() {
            found
                .push("a reference has a title: what the page or the file calls itself".to_owned());
        }
        found.extend(one_line("the title", &self.title));
        found.extend(one_line("what was taken", &self.taken));
        if !is_day(&self.fetched) {
            found.push(format!(
                "the day it was fetched is written as 2027-01-31, and `{}` is not one",
                self.fetched.replace(|c: char| c.is_control(), " ")
            ));
        }
        let hex = self.hash.len() == 64
            && self
                .hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !self.hash.is_empty() && !hex {
            found.push("the hash is SHA-256 as 64 hexadecimal digits".to_owned());
        }
        if !self.part.is_empty()
            && let Some(problem) = id_problem(&self.part)
        {
            found.push(problem);
        }
        // A file's name is only a name: it is joined to `refs/`.
        let named = !self.file.is_empty()
            && !self.file.starts_with('.')
            && self.file.len() <= 80
            && self
                .file
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
        match (self.kept, self.file.is_empty()) {
            (Kept::File, _) if !named => {
                found.push(
                    "a reference kept in a file names it, and the name is only a name".to_owned(),
                );
            }
            (Kept::Nowhere | Kept::Database, false) => {
                found.push("a reference that is not kept in a file names none".to_owned());
            }
            _ => {}
        }
        found
    }

    /// One line for a list.
    pub fn line(&self) -> String {
        let mut line = format!(
            "{} {}: {} <{}>",
            self.id,
            self.what.name(),
            self.title,
            self.address
        );
        if !self.part.is_empty() {
            line.push_str(&format!(", of {}", self.part));
        }
        line.push_str(&format!(", fetched {}", self.fetched));
        line
    }

    /// Everything known of it, a line for each thing.
    pub fn text(&self) -> String {
        let mut text = format!("{} ({})\n", self.id, self.what.name());
        let mut say = |what: &str, value: &str| {
            if !value.is_empty() {
                text.push_str(&format!("  {what}: {value}\n"));
            }
        };
        say("title", &self.title);
        say("address", &self.address);
        say("part", &self.part);
        say("fetched", &self.fetched);
        say("taken", &self.taken);
        if !self.hash.is_empty() {
            say("sha256", &self.hash);
            say("size", &format!("{} bytes", self.size));
        }
        say(
            "kept",
            &match self.kept {
                Kept::Nowhere if self.hash.is_empty() => "only its address".to_owned(),
                Kept::Nowhere => "only its address and hash".to_owned(),
                Kept::Database => "in the database".to_owned(),
                Kept::File => format!("in {DIRECTORY}/{}", self.file),
            },
        );
        text
    }
}

/// A project's references, as its file holds them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct References {
    pub references: Vec<Reference>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OnDisk {
    format: u32,
    references: Vec<Reference>,
}

impl References {
    /// Reads the file's text.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let read: OnDisk = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if read.format != 1 {
            return Err(format!(
                "it is in format {}, and this dreamer-audio reads format 1",
                read.format
            ));
        }
        let mut seen: Vec<&str> = Vec::new();
        for reference in &read.references {
            let problems = reference.problems();
            if !problems.is_empty() {
                return Err(format!(
                    "the reference to {}: {}",
                    reference.address.replace(|c: char| c.is_control(), " "),
                    problems.join("; ")
                ));
            }
            if seen.contains(&reference.id.as_str()) {
                return Err(format!("{} is there twice", reference.address));
            }
            seen.push(&reference.id);
        }
        Ok(Self {
            references: read.references,
        })
    }

    /// The file's text: the same references give the same bytes.
    pub fn to_json(&self) -> String {
        let mut references = self.references.clone();
        references.sort_by(|a, b| a.id.cmp(&b.id));
        let mut text = serde_json::to_string_pretty(&OnDisk {
            format: 1,
            references,
        })
        .expect("references are JSON");
        text.push('\n');
        text
    }

    pub fn get(&self, id: &str) -> Option<&Reference> {
        self.references.iter().find(|reference| reference.id == id)
    }

    /// Puts a reference in, in place of the one with its id. The one
    /// that was there.
    pub fn put(&mut self, reference: Reference) -> Option<Reference> {
        let old = self.take(&reference.id);
        self.references.push(reference);
        self.references.sort_by(|a, b| a.id.cmp(&b.id));
        old
    }

    /// Takes a reference out, and gives it.
    pub fn take(&mut self, id: &str) -> Option<Reference> {
        let at = self
            .references
            .iter()
            .position(|reference| reference.id == id)?;
        Some(self.references.remove(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_no_address_is_named_plainly_and_is_never_a_link() {
        for address in ["file:overdrive.cir", "file:TS-808_v2.asc"] {
            assert!(is_local(address), "{address}");
            assert!(!is_address(address), "{address}");
            let reference = Reference {
                id: id_of(address),
                address: address.to_owned(),
                title: "A netlist".to_owned(),
                fetched: "2026-12-26".to_owned(),
                ..Reference::default()
            };
            assert_eq!(reference.problems(), Vec::<String>::new());
        }
        for address in [
            "file:",
            "file:../circuit.json",
            "file:/etc/passwd",
            "file:.hidden",
            "file:a b.cir",
            "file://host/x.cir",
            "overdrive.cir",
        ] {
            assert!(!is_local(address), "{address}");
        }
    }

    fn datasheet() -> Reference {
        let address = "https://www.ti.com/lit/ds/symlink/tl072.pdf";
        Reference {
            id: id_of(address),
            what: What::Datasheet,
            address: address.to_owned(),
            title: "TL07xx Low-Noise FET-Input Operational Amplifiers".to_owned(),
            fetched: "2027-01-02".to_owned(),
            hash: "ab".repeat(32),
            size: 1_234_567,
            kept: Kept::File,
            file: format!("{}.pdf", id_of(address)),
            taken: "supply range, slew rate, pinout".to_owned(),
            part: "TL072".to_owned(),
        }
    }

    #[test]
    fn a_reference_is_named_for_its_address() {
        let one = id_of("https://www.ti.com/lit/ds/symlink/tl072.pdf");
        assert_eq!(one.len(), 10);
        assert!(one.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(one, id_of("https://www.ti.com/lit/ds/symlink/tl072.pdf"));
        assert_ne!(one, id_of("https://www.ti.com/lit/ds/symlink/tl071.pdf"));
    }

    #[test]
    fn a_record_that_cannot_be_kept_says_why() {
        assert_eq!(datasheet().problems(), Vec::<String>::new());
        let said = |change: fn(&mut Reference)| {
            let mut reference = datasheet();
            change(&mut reference);
            reference.problems().join("; ")
        };
        for address in [
            "file:///etc/passwd",
            "ftp://x/y",
            "https://a b",
            "tl072.pdf",
            "",
        ] {
            let mut reference = datasheet();
            address.clone_into(&mut reference.address);
            assert!(
                reference.problems()[0].starts_with("a reference's address begins http://"),
                "{address}"
            );
        }
        assert_eq!(
            said(|r| "0123456789".clone_into(&mut r.id)),
            "the reference's id is not the one its address gives"
        );
        assert!(said(|r| r.title.clear()).starts_with("a reference has a title"));
        assert_eq!(
            said(|r| "a\nb".clone_into(&mut r.title)),
            "the title is one line of text"
        );
        assert_eq!(
            said(|r| "yesterday".clone_into(&mut r.fetched)),
            "the day it was fetched is written as 2027-01-31, and `yesterday` is not one"
        );
        assert!(said(|r| "2027-13-01".clone_into(&mut r.fetched)).contains("is not one"));
        assert_eq!(
            said(|r| "ABCD".clone_into(&mut r.hash)),
            "the hash is SHA-256 as 64 hexadecimal digits"
        );
        assert!(said(|r| "../x".clone_into(&mut r.part)).contains("is not a part's id"));
        for file in ["../../x.pdf", "/tmp/x.pdf", ".hidden", "a/b.pdf", ""] {
            let mut reference = datasheet();
            file.clone_into(&mut reference.file);
            assert_eq!(
                reference.problems(),
                ["a reference kept in a file names it, and the name is only a name"],
                "{file}"
            );
        }
        assert_eq!(
            said(|r| r.kept = Kept::Nowhere),
            "a reference that is not kept in a file names none"
        );
    }

    #[test]
    fn a_projects_references_are_a_file_that_is_the_same_for_the_same_references() {
        let mut one = References::default();
        let article = Reference {
            id: id_of("https://example.org/fuzz"),
            what: What::Article,
            address: "https://example.org/fuzz".to_owned(),
            title: "How the fuzz works".to_owned(),
            fetched: "2027-01-03".to_owned(),
            ..Reference::default()
        };
        let sheet = Reference {
            part: String::new(),
            ..datasheet()
        };
        assert_eq!(one.put(article.clone()), None);
        assert_eq!(one.put(sheet.clone()), None);
        let mut other = References::default();
        other.put(sheet.clone());
        other.put(article.clone());
        let text = one.to_json();
        assert_eq!(text, other.to_json());
        assert!(
            text.starts_with("{\n  \"format\": 1,\n  \"references\": [\n") && text.ends_with("}\n")
        );
        // What is not known is not written.
        assert!(
            !text.contains("\"part\"") && text.matches("\"hash\"").count() == 1,
            "{text}"
        );
        assert_eq!(References::from_json(&text).unwrap(), one);

        // The same address again takes the place of the first.
        let later = Reference {
            fetched: "2027-02-01".to_owned(),
            ..article.clone()
        };
        assert_eq!(one.put(later.clone()), Some(article));
        assert_eq!(one.references.len(), 2);
        assert_eq!(one.get(&later.id), Some(&later));
        assert_eq!(one.take(&later.id), Some(later));
        assert_eq!(one.take("0000000000"), None);

        // A file that is not one says why.
        assert!(References::from_json("[]").is_err());
        assert_eq!(
            References::from_json("{\"format\": 2, \"references\": []}").unwrap_err(),
            "it is in format 2, and this dreamer-audio reads format 1"
        );
        let bad = text.replace("https://example.org/fuzz", "file:///etc/passwd");
        assert!(
            References::from_json(&bad)
                .unwrap_err()
                .starts_with("the reference to file:///etc/passwd: a reference's address begins")
        );
        let twice = References {
            references: vec![sheet.clone(), sheet],
        };
        assert!(
            References::from_json(&twice.to_json())
                .unwrap_err()
                .ends_with("is there twice")
        );
    }

    #[test]
    fn a_reference_is_said_in_a_line_and_in_full() {
        let sheet = datasheet();
        assert_eq!(
            sheet.line(),
            format!(
                "{} datasheet: TL07xx Low-Noise FET-Input Operational Amplifiers \
                 <https://www.ti.com/lit/ds/symlink/tl072.pdf>, of TL072, fetched 2027-01-02",
                sheet.id
            )
        );
        assert_eq!(
            sheet.text(),
            format!(
                "{id} (datasheet)\n  title: TL07xx Low-Noise FET-Input Operational Amplifiers\n  \
                 address: https://www.ti.com/lit/ds/symlink/tl072.pdf\n  part: TL072\n  fetched: \
                 2027-01-02\n  taken: supply range, slew rate, pinout\n  sha256: {hash}\n  size: \
                 1234567 bytes\n  kept: in refs/{id}.pdf\n",
                id = sheet.id,
                hash = sheet.hash
            )
        );
        let bare = Reference {
            hash: String::new(),
            size: 0,
            kept: Kept::Nowhere,
            file: String::new(),
            ..sheet
        };
        assert!(bare.text().ends_with("  kept: only its address\n"));
        for what in What::ALL {
            assert_eq!(What::named(what.name()), Some(what));
        }
        assert_eq!(What::named("book"), None);
        assert_eq!(Kept::named("file"), Some(Kept::File));
    }
}
