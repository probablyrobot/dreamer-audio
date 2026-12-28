//! A finished design as one package (`docs/build.md`): which files it
//! is, what each was made from, the cover that names it, and the one
//! archive they go into. Nothing here makes a file of the design: each
//! comes from the writer there is for it, and this lists them. No I/O.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::build::{Gate, Page, Plan};
use crate::scene::Palette;

/// The format of a `manifest.json`.
pub const FORMAT: u32 = 1;
/// The files of a package that its manifest does not list: itself, and
/// the archive, which holds the manifest.
pub const MANIFEST: &str = "manifest.json";
/// The parts of a package, in the order a cover names them: a folder,
/// and what is in it.
pub const PARTS: [(&str, &str); 6] = [
    ("schematic", "the schematic, by stage and as a single sheet"),
    ("bom", "the bill of materials, with where to buy"),
    ("board", "the board's files for a maker"),
    (
        "enclosure",
        "the enclosure's drawings, its drilling templates, the artwork's print files, and the \
         box with what is on it as STL and STEP",
    ),
    (
        "pictures",
        "the finished box, from several sides, and each panel's artwork with what is on the \
         panel drawn over",
    ),
    (
        "plan",
        "the production plan, its checklist and each seller's order",
    ),
];

/// One file of a package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Where it is in the package, with `/` between folders.
    pub file: String,
    /// SHA-256 of its bytes, in hexadecimal.
    pub sha256: String,
    pub bytes: u64,
    /// What of the project it was made from.
    pub of: String,
    /// What it is.
    pub about: String,
}

/// What a package is: its manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub format: u32,
    /// The design's name: its project's.
    pub name: String,
    /// The design's version: what its plan was made from (`Plan::of`),
    /// a hash of the project's files as they stood.
    pub version: String,
    /// The commit the projects repository was at, or nothing where it
    /// has none.
    pub commit: String,
    /// Whether the project's files were other than that commit's.
    pub changed: bool,
    /// The day the package is of, as `2027-01-31`: the one its drawings
    /// carry and the age of what pages said is counted to. It is given
    /// to whoever makes a package, and is the one thing in it that is
    /// not the project's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub day: String,
    /// Whether every gate passes.
    pub ready: bool,
    pub gates: Vec<Gate>,
    /// What a finished design has and this one has not, each with why.
    pub lacks: Vec<String>,
    /// What is said of the box's artwork where it has a brief or a
    /// painting: what was asked for, and what was measured of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artwork: Vec<String>,
    pub files: Vec<Entry>,
}

impl Package {
    /// A package of a plan, with nothing in it yet.
    pub fn of(plan: &Plan, commit: &str, changed: bool) -> Self {
        Self {
            format: FORMAT,
            name: plan.name.clone(),
            version: plan.of.clone(),
            commit: commit.to_owned(),
            changed,
            day: String::new(),
            ready: plan.ready,
            gates: plan.gates.clone(),
            lacks: Vec::new(),
            artwork: Vec::new(),
            files: Vec::new(),
        }
    }

    /// The files in the one order they are listed and archived.
    pub fn put_in_order(&mut self) {
        self.files.sort_by(|a, b| a.file.cmp(&b.file));
    }

    /// The manifest as it is written.
    pub fn manifest(&self) -> String {
        format!(
            "{:#}\n",
            serde_json::to_value(self).expect("a manifest is plain data")
        )
    }

    /// Reads a manifest. Why not, in words.
    pub fn read(text: &str) -> Result<Self, String> {
        let read: Self = serde_json::from_str(text)
            .map_err(|error| format!("this is not a manifest: {error}"))?;
        if read.format != FORMAT {
            return Err(format!(
                "it is in format {}, and this dreamer-audio reads format {FORMAT}",
                read.format
            ));
        }
        Ok(read)
    }

    /// The commit as a cover says it.
    fn at(&self) -> String {
        if self.commit.is_empty() {
            "the projects repository has no commit yet".to_owned()
        } else if self.changed {
            format!(
                "commit {} of the projects repository, with changes that are not committed",
                self.commit
            )
        } else {
            format!("commit {} of the projects repository", self.commit)
        }
    }

    /// What is said first, on the cover: ready, or not and why.
    pub fn standing(&self) -> String {
        if self.ready && self.lacks.is_empty() {
            return "Ready: every gate passes.".to_owned();
        }
        let short = self
            .gates
            .iter()
            .filter(|gate| gate.state != "pass")
            .count();
        let mut said = "NOT READY".to_owned();
        if short > 0 {
            let _ = write!(said, ": {short} of {} gates do not pass", self.gates.len());
        }
        if !self.lacks.is_empty() {
            let _ = write!(
                said,
                "{} {} of a finished design {} not here",
                if short > 0 { ", and" } else { ":" },
                if self.lacks.len() == 1 {
                    "one part".to_owned()
                } else {
                    format!("{} parts", self.lacks.len())
                },
                if self.lacks.len() == 1 { "is" } else { "are" }
            );
        }
        said.push('.');
        said
    }

    /// The cover's sections: a heading and its lines, a line that
    /// begins `- ` being an item of a list.
    pub fn sections(&self) -> Vec<(&'static str, Vec<String>)> {
        let mut design = vec![
            format!("Version {}", self.version),
            format!("At {}", self.at()),
        ];
        if !self.day.is_empty() {
            design.push(format!(
                "Packaged as of {}: the day its drawings carry",
                self.day
            ));
        }
        design.push(self.standing());
        let mut sections = vec![("The design", design)];
        sections.push((
            "Gates",
            self.gates
                .iter()
                .map(|gate| {
                    format!(
                        "- {}: {} ({}); `{}` shows it",
                        gate.name, gate.state, gate.said, gate.command
                    )
                })
                .collect(),
        ));
        if !self.lacks.is_empty() {
            sections.push((
                "Not here",
                self.lacks.iter().map(|lack| format!("- {lack}")).collect(),
            ));
        }
        if !self.artwork.is_empty() {
            sections.push((
                "The artwork",
                self.artwork
                    .iter()
                    .map(|line| format!("- {line}"))
                    .collect(),
            ));
        }
        let mut within: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
        for entry in &self.files {
            let folder = entry.file.split_once('/').map_or("", |(folder, _)| folder);
            let (count, bytes) = within.entry(folder).or_default();
            *count += 1;
            *bytes += entry.bytes;
        }
        let mut holds = Vec::new();
        for (folder, about) in PARTS {
            if let Some((count, bytes)) = within.get(folder) {
                holds.push(format!(
                    "- `{folder}/`: {about}; {count} {}, {bytes} bytes",
                    if *count == 1 { "file" } else { "files" }
                ));
            }
        }
        holds.push(format!(
            "- `{MANIFEST}`: each file with its SHA-256 and what it was made from"
        ));
        sections.push(("What is in it", holds));
        sections.push((
            "To know",
            vec![
                "- Every file was written by the workbench from the project as it stood; the \
                 version is a hash of the project's files, so another version is another design."
                    .to_owned(),
                "- A gate that is `unknown` is not a pass. Nothing here is certified, and \
                 nothing was ordered."
                    .to_owned(),
            ],
        ));
        sections
    }

    /// The cover as Markdown.
    pub fn cover(&self) -> String {
        let mut text = format!("# {}\n", self.name);
        for (heading, lines) in self.sections() {
            let _ = write!(text, "\n## {heading}\n\n");
            let list = lines.iter().all(|line| line.starts_with("- "));
            for line in lines {
                text.push_str(&line);
                // Lines that are no list are paragraphs of their own.
                text.push_str(if list { "\n" } else { "\n\n" });
            }
            if !list {
                text.pop();
            }
        }
        text
    }

    /// The cover as pages, laid out as a plan's are.
    pub fn pages(&self, palette: &Palette) -> Vec<Page> {
        crate::build::document(&self.name, &self.sections(), palette)
    }
}

/// One archive of files, as a tar (ustar) of these names and bytes in
/// the order given: every file owned by nobody, of no time, readable by
/// all, so the same files are the same bytes. A name is at most 100
/// bytes, or 255 with a `/` to break it at.
pub fn tar(files: &[(String, &[u8])]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for (name, bytes) in files {
        let (prefix, short) = if name.len() <= 100 {
            ("", name.as_str())
        } else {
            // Broken at a `/` that leaves each part its room.
            name.char_indices()
                .filter(|(_, c)| *c == '/')
                .map(|(at, _)| (&name[..at], &name[at + 1..]))
                .find(|(prefix, short)| prefix.len() <= 155 && short.len() <= 100)
                .ok_or_else(|| format!("`{name}` is too long a name for the archive"))?
        };
        if !name.is_ascii() || name.starts_with('/') || name.split('/').any(|part| part == "..") {
            return Err(format!("`{name}` is not a name for the archive"));
        }
        let mut head = [0_u8; 512];
        let mut put = |at: usize, text: &[u8]| head[at..at + text.len()].copy_from_slice(text);
        put(0, short.as_bytes());
        put(100, b"0000644\0");
        put(108, b"0000000\0");
        put(116, b"0000000\0");
        put(124, format!("{:011o}\0", bytes.len()).as_bytes());
        put(136, b"00000000000\0");
        // The sum is taken with its own field as spaces.
        put(148, b"        ");
        put(156, b"0");
        put(257, b"ustar\0");
        put(263, b"00");
        put(345, prefix.as_bytes());
        let sum: u32 = head.iter().map(|byte| u32::from(*byte)).sum();
        head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend_from_slice(&head);
        out.extend_from_slice(bytes);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    // Two empty blocks end it.
    out.resize(out.len() + 1024, 0);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The archive is read back here by its blocks alone: a name, a
    /// size in octal, a sum, the bytes, and two empty blocks at its end.
    #[test]
    fn an_archive_holds_its_files_in_order_and_is_the_same_bytes_each_time() {
        let long = format!("design/{}/{}.txt", "d".repeat(60), "f".repeat(60));
        let files: Vec<(String, &[u8])> = vec![
            ("design/manifest.json".to_owned(), b"{}\n"),
            ("design/empty".to_owned(), b""),
            (long.clone(), &[7_u8; 1000]),
        ];
        let archive = tar(&files).unwrap();
        assert_eq!(archive, tar(&files).unwrap());
        assert_eq!(archive.len() % 512, 0);
        let mut read: Vec<(String, Vec<u8>)> = Vec::new();
        let mut at = 0;
        while archive[at..at + 512].iter().any(|byte| *byte != 0) {
            let head = &archive[at..at + 512];
            let text = |from: usize, most: usize| {
                let field = &head[from..from + most];
                let end = field.iter().position(|byte| *byte == 0).unwrap_or(most);
                String::from_utf8(field[..end].to_vec()).unwrap()
            };
            let (short, prefix) = (text(0, 100), text(345, 155));
            let size = usize::from_str_radix(text(124, 12).trim(), 8).unwrap();
            // The sum of the head with its own field as spaces.
            let sum: u32 = head
                .iter()
                .enumerate()
                .map(|(i, byte)| {
                    if (148..156).contains(&i) {
                        32
                    } else {
                        u32::from(*byte)
                    }
                })
                .sum();
            assert_eq!(u32::from_str_radix(text(148, 8).trim(), 8).unwrap(), sum);
            assert_eq!(text(257, 6), "ustar");
            assert_eq!(head[156], b'0');
            // Nobody's, of no time.
            assert_eq!(text(136, 12), "00000000000");
            let name = if prefix.is_empty() {
                short
            } else {
                format!("{prefix}/{short}")
            };
            read.push((name, archive[at + 512..at + 512 + size].to_vec()));
            at += 512 + size.div_ceil(512) * 512;
        }
        assert_eq!(archive.len() - at, 1024);
        assert_eq!(read.len(), 3);
        for ((name, bytes), (read_name, read_bytes)) in files.iter().zip(&read) {
            assert_eq!(name, read_name);
            assert_eq!(bytes, &read_bytes.as_slice());
        }
        for (name, why) in [
            ("/etc/passwd", "`/etc/passwd` is not a name for the archive"),
            ("a/../b", "`a/../b` is not a name for the archive"),
            ("caf\u{e9}", "`caf\u{e9}` is not a name for the archive"),
        ] {
            assert_eq!(tar(&[(name.to_owned(), b"")]).unwrap_err(), why);
        }
        let endless = "n".repeat(120);
        assert_eq!(
            tar(&[(endless.clone(), b"")]).unwrap_err(),
            format!("`{endless}` is too long a name for the archive")
        );
    }

    #[test]
    fn a_manifest_reads_back_and_a_cover_says_what_is_not_ready() {
        let gate = |name: &str, state: &str| Gate {
            name: name.to_owned(),
            state: state.to_owned(),
            said: "so".to_owned(),
            command: "daudio".to_owned(),
        };
        let mut package = Package {
            format: FORMAT,
            name: "overdrive".to_owned(),
            version: "0123456789ab".to_owned(),
            commit: "c0ffee".to_owned(),
            changed: true,
            day: "2027-01-31".to_owned(),
            ready: false,
            gates: vec![gate("circuit", "pass"), gate("targets", "unknown")],
            lacks: vec!["the board's files: the project has no board".to_owned()],
            artwork: vec!["To dominate: red".to_owned()],
            files: vec![
                Entry {
                    file: "plan/plan.md".to_owned(),
                    sha256: "00".to_owned(),
                    bytes: 10,
                    of: "the project".to_owned(),
                    about: "the plan".to_owned(),
                },
                Entry {
                    file: "bom/overdrive-bom.csv".to_owned(),
                    sha256: "11".to_owned(),
                    bytes: 20,
                    of: "circuit.json".to_owned(),
                    about: "the bill".to_owned(),
                },
            ],
        };
        package.put_in_order();
        assert_eq!(package.files[0].file, "bom/overdrive-bom.csv");
        assert_eq!(Package::read(&package.manifest()).unwrap(), package);
        assert_eq!(
            Package::read(&package.manifest().replace("\"format\": 1", "\"format\": 9"))
                .unwrap_err(),
            "it is in format 9, and this dreamer-audio reads format 1"
        );
        assert!(
            Package::read("[]")
                .unwrap_err()
                .starts_with("this is not a manifest: ")
        );
        // An unknown gate is not a pass, and what is not there is said.
        assert_eq!(
            package.standing(),
            "NOT READY: 1 of 2 gates do not pass, and one part of a finished design is not here."
        );
        let cover = package.cover();
        assert!(cover.starts_with("# overdrive\n\n## The design\n\nVersion 0123456789ab\n\n"));
        assert!(cover.contains(
            "At commit c0ffee of the projects repository, with changes that are not committed"
        ));
        // The day is said after the commit, and left out where none is given.
        assert!(cover.contains(
            "not committed\n\nPackaged as of 2027-01-31: the day its drawings carry\n\nNOT READY"
        ));
        let undated = Package {
            day: String::new(),
            ..package.clone()
        };
        assert!(!undated.cover().contains("Packaged as of"));
        assert!(!undated.manifest().contains("\"day\""));
        assert!(cover.contains("- targets: unknown (so); `daudio` shows it\n"));
        assert!(cover.contains("\n## Not here\n\n- the board's files: the project has no board\n"));
        assert!(cover.contains("\n## The artwork\n\n- To dominate: red\n"));
        assert!(
            cover
                .contains("- `bom/`: the bill of materials, with where to buy; 1 file, 20 bytes\n")
        );
        package.gates[1].state = "pass".to_owned();
        package.ready = true;
        package.lacks.clear();
        assert_eq!(package.standing(), "Ready: every gate passes.");
    }
}
