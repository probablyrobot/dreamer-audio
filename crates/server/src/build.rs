//! The production plan of a project (`docs/build.md`): gathered from
//! what the project's files, the catalogue, the offers kept and a run at
//! rest say (`daudio_core::build` works it out), with what the project
//! keeps for it in `build.json`. Only this module writes that file.
//!
//! Nothing is run here: a run at rest is given, or there is none and the
//! plan says so.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use daudio_core::board::scene::{Seen, Sheet, picture_marked};
use daudio_core::build::{
    BuildOp, Choices, FILE, HEADINGS, Inputs, Page, Plan, batch_bill, derive,
};
use daudio_core::buying::{Asked, plan as buying_plan};
use daudio_core::circuit::Circuit;
use daudio_core::measure::Verdict;
use daudio_core::parts::Part;
use daudio_core::results::OperatingPoint;
use daudio_core::scene::{PAPER, Palette, Picture};
use sha2::{Digest, Sha256};

use crate::buying::Shelf;
use crate::circuits::write_whole;
use crate::sim::report::Report;

/// What a project keeps for building. No file is the usual.
pub fn kept(directory: &Path) -> Result<Choices, String> {
    let file = directory.join(FILE);
    match fs::read_to_string(&file) {
        Ok(text) => {
            Choices::from_json(&text).map_err(|problem| format!("{}: {problem}", file.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Choices::default()),
        Err(error) => Err(format!("{}: {error}", file.display())),
    }
}

/// Changes what a project keeps, all of the operations or none, and says
/// what each did. Nothing is written when nothing is different, and no
/// file is made to hold the usual.
pub fn edit(directory: &Path, ops: &[BuildOp]) -> Result<Vec<String>, String> {
    if ops.is_empty() {
        return Err("no change was given".to_owned());
    }
    let had = kept(directory)?;
    let mut now = had.clone();
    let mut said = Vec::new();
    for (at, op) in ops.iter().enumerate() {
        let (next, did) = now.changed_by(op).map_err(|problem| {
            if ops.len() == 1 {
                problem
            } else {
                format!("change {}: {problem}; nothing was changed", at + 1)
            }
        })?;
        now = next;
        said.push(did);
    }
    let file = directory.join(FILE);
    if now != had && !(now.is_empty() && !file.exists()) {
        write_whole(&file, &now.to_json())
            .map_err(|error| format!("{}: {error}", file.display()))?;
    }
    Ok(said)
}

/// The circuit at rest as a plan takes it: every net's voltage, and what
/// each supply gives.
#[derive(Debug, Clone, PartialEq)]
pub struct Rest {
    pub point: OperatingPoint,
    /// A supply's name, its volts and its amperes.
    pub supplies: Vec<(String, f64, f64)>,
}

/// What a report of the analysis at rest gives a plan; none of another
/// kind of report.
pub fn rest_of(report: &Report) -> Option<Rest> {
    let point = report.at_rest()?;
    let supplies = report
        .table("supplies")
        .and_then(|table| {
            let volts = table.column("voltage")?;
            let amps = table.column("current")?;
            Some(
                table
                    .rows
                    .iter()
                    .zip(volts.iter().zip(amps))
                    .map(|(name, (volts, amps))| (name.clone(), *volts, *amps))
                    .collect(),
            )
        })
        .unwrap_or_default();
    Some(Rest { point, supplies })
}

/// What a plan is gathered from, beside the project's own files.
pub struct Given<'a> {
    pub directory: &'a Path,
    /// The project's name.
    pub name: &'a str,
    pub circuit: &'a Circuit,
    pub catalogue: &'a [Part],
    pub shelf: &'a Shelf,
    /// The run at rest of the circuit as it is, where there is one.
    pub rest: Option<&'a Rest>,
    /// What the targets were found to be, where they were measured.
    pub verdicts: Option<&'a [Verdict]>,
    /// What is wrong with what is recorded of sources.
    pub refs: &'a [String],
    pub today: &'a str,
}

/// A plan with what it was made of that a picture needs.
pub struct Planned {
    pub plan: Plan,
    pub board: Option<daudio_core::board::Board>,
    /// What is bought where for the batch, and the sellers it names.
    pub buying: Option<daudio_core::buying::Buying>,
    pub sellers: Vec<daudio_core::buying::Seller>,
}

/// The files of a project a plan is made from: when one changes, a plan
/// written before is out of date.
const FILES: [&str; 7] = [
    "circuit.json",
    "board.json",
    "enclosure.json",
    "bom.json",
    "heat.json",
    "targets.json",
    FILE,
];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// SHA-256 of bytes, in hexadecimal: what a package's manifest says of
/// each file.
pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Where a project stands in the projects repository: the commit it is
/// at, and whether anything of the project is other than that commit's.
pub fn revision(
    git: &crate::git::Git,
    repository: &crate::projects::Repository,
    project: &daudio_core::ProjectPath,
) -> (String, bool) {
    let (head, _) = crate::measure::revision(git, repository, project);
    if head.is_empty() {
        return (head, false);
    }
    let folder = format!("projects/{project}");
    let changed = git
        .run(
            repository.root(),
            &["status", "--porcelain", "--", folder.as_str()],
        )
        .is_ok_and(|said| !said.trim().is_empty());
    (head, changed)
}

/// The name of what a plan is made from: the project's files and what is
/// bought where, as one hash. Twelve digits are enough to tell two
/// states of one project apart.
fn of(directory: &Path, buying: &str) -> String {
    let mut hash = Sha256::new();
    for name in FILES {
        hash.update(name.as_bytes());
        hash.update([0]);
        if let Ok(bytes) = fs::read(directory.join(name)) {
            hash.update(&bytes);
        }
        hash.update([0]);
    }
    // The pictures the artwork places are of the design too.
    let art = directory.join(crate::enclosure::ART);
    let mut pictures: Vec<String> = fs::read_dir(&art)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| daudio_core::enclosure::art::is_picture_name(name))
        .collect();
    pictures.sort();
    for name in pictures {
        hash.update(name.as_bytes());
        hash.update([0]);
    }
    hash.update(buying.as_bytes());
    hex(&hash.finalize())[..12].to_owned()
}

/// Gathers a project's plan.
pub fn planned(given: &Given<'_>) -> Result<Planned, String> {
    let directory = given.directory;
    let choices = kept(directory)?;
    let board = crate::enclosure::board(directory);
    let enclosure = crate::enclosure::kept(directory).map_err(|error| error.to_string())?;
    let point = given.rest.map(|rest| &rest.point);
    let bom = crate::bom::of(directory, given.circuit, given.catalogue, point)
        .map_err(|error| error.to_string())?;
    let bom_kept = crate::bom::kept(directory).map_err(|error| error.to_string())?;
    let place = if bom_kept.place.region.is_empty() {
        bom_kept.place.or(&given.shelf.place)
    } else {
        bom_kept.place.clone()
    };
    // What is bought is the batch, with its spares.
    let batch = batch_bill(&bom, choices.units);
    let buying = if place.region.is_empty() {
        Err("no region says where this is bought: set one with `daudio bom region CC`".to_owned())
    } else {
        buying_plan(
            &batch,
            given.catalogue,
            &given.shelf.sellers,
            &given.shelf.offers,
            &Asked {
                place: &place,
                builds: 1,
                prefer: "lowest",
                only: &[],
                today: given.today,
            },
        )
    };
    let heat = match given.rest {
        Some(rest) => {
            let kept = crate::heat::kept(directory).map_err(|error| error.to_string())?;
            Some(daudio_core::heat::derive(
                given.circuit,
                given.catalogue,
                &kept,
                &rest.point,
                None,
            ))
        }
        None => None,
    };
    let targets = crate::measure::targets(directory)?;
    let bought = buying
        .as_ref()
        .map_or_else(Clone::clone, daudio_core::buying::Buying::text);
    let of = of(directory, &bought);
    let plan = derive(&Inputs {
        name: given.name,
        circuit: given.circuit,
        catalogue: given.catalogue,
        board: board.as_ref(),
        enclosure: enclosure.shape.is_some().then_some(&enclosure),
        bom: &bom,
        buying: buying.as_ref().map_err(String::as_str),
        point,
        supplies: given.rest.map_or(&[], |rest| rest.supplies.as_slice()),
        heat: heat.as_ref(),
        targets: targets.targets.len(),
        verdicts: given.verdicts,
        refs: given.refs,
        choices: &choices,
        of: &of,
    });
    Ok(Planned {
        plan,
        board,
        buying: buying.ok(),
        sellers: given.shelf.sellers.clone(),
    })
}

/// The pictures a plan's document has, by the names it gives them: the
/// board with each step's parts ringed, from the side they are on, and
/// the wires.
pub fn pictures(
    planned: &Planned,
    circuit: &Circuit,
    catalogue: &[Part],
    palette: &Palette,
) -> BTreeMap<String, Picture> {
    let mut pictures = BTreeMap::new();
    if let Some(board) = &planned.board {
        for (at, step) in planned.plan.assembly.iter().enumerate() {
            if !step.picture {
                continue;
            }
            let references: Vec<&str> = step
                .parts
                .iter()
                .map(|part| part.reference.as_str())
                .collect();
            // A stripboard is looked at from the side its parts are on.
            let sheet = Sheet {
                seen: Seen {
                    back: false,
                    layers: None,
                },
                palette: *palette,
                title: None,
            };
            pictures.insert(
                format!("step-{}", at + 1),
                picture_marked(board, circuit, catalogue, &sheet, &references),
            );
        }
    }
    if let Some(wiring) = planned.plan.wiring_picture(palette) {
        pictures.insert("wiring".to_owned(), wiring);
    }
    pictures
}

/// Pages as one PDF, A4, with the headings that begin on each page as
/// its outline. The same pages give the same bytes: no date and no
/// producer is written.
pub fn pdf(pages: &[Page]) -> Result<Vec<u8>, String> {
    use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, TextStr};
    // A4 in points.
    const SHEET: [f32; 2] = [595.276, 841.89];
    let mut alloc = Ref::new(1);
    let catalog = alloc.bump();
    let tree = alloc.bump();
    let outline = alloc.bump();
    let mut pdf = Pdf::new();
    let mut page_ids = Vec::new();
    let mut marks: Vec<(String, Ref)> = Vec::new();
    let name = Name(b"S");
    for page in pages {
        let (page_id, content_id) = (alloc.bump(), alloc.bump());
        let drawn = crate::render::tree(&page.svg)?;
        // Text is written as its outlines. With the fonts put in, the
        // writer names them in an order that is another each time it
        // runs, and the same plan would not be the same bytes.
        let options = svg2pdf::ConversionOptions {
            embed_text: false,
            ..svg2pdf::ConversionOptions::default()
        };
        let (chunk, drawn_id) = svg2pdf::to_chunk(&drawn, options)
            .map_err(|error| format!("a page cannot be written as PDF: {error}"))?;
        let mut map = HashMap::new();
        let chunk = chunk.renumber(|old| *map.entry(old).or_insert_with(|| alloc.bump()));
        let drawn_id = map[&drawn_id];
        let mut written = pdf.page(page_id);
        written.media_box(Rect::new(0.0, 0.0, SHEET[0], SHEET[1]));
        written.parent(tree);
        written.contents(content_id);
        written.resources().x_objects().pair(name, drawn_id);
        written.finish();
        let mut content = Content::new();
        // The drawing is one unit square: as large as the sheet.
        content
            .transform([SHEET[0], 0.0, 0.0, SHEET[1], 0.0, 0.0])
            .x_object(name);
        pdf.stream(content_id, &content.finish());
        pdf.extend(&chunk);
        for heading in &page.headings {
            marks.push((heading.clone(), page_id));
        }
        page_ids.push(page_id);
    }
    let mark_ids: Vec<Ref> = marks.iter().map(|_| alloc.bump()).collect();
    let mut root = pdf.catalog(catalog);
    root.pages(tree);
    if !marks.is_empty() {
        root.outlines(outline);
    }
    root.finish();
    pdf.pages(tree)
        .kids(page_ids.iter().copied())
        .count(i32::try_from(page_ids.len()).unwrap_or(i32::MAX));
    if let (Some(first), Some(last)) = (mark_ids.first(), mark_ids.last()) {
        pdf.outline(outline)
            .first(*first)
            .last(*last)
            .count(i32::try_from(marks.len()).unwrap_or(i32::MAX));
        for (at, (title, page)) in marks.iter().enumerate() {
            let mut item = pdf.outline_item(mark_ids[at]);
            item.title(TextStr(title)).parent(outline);
            if at > 0 {
                item.prev(mark_ids[at - 1]);
            }
            if let Some(next) = mark_ids.get(at + 1) {
                item.next(*next);
            }
            item.dest().page(*page).fit();
        }
    }
    Ok(in_order(pdf.finish()))
}

/// A document with the entries of each list of resources in order. The
/// writer of a page lists what the page uses (`/xo3 84 0 R`, a line
/// each) in an order that is another each time it runs; the entries
/// themselves are the same. Sorting a run of such lines moves no object
/// and changes no length, so every place the document's table names
/// still holds, and the same pages are the same bytes.
fn in_order(mut bytes: Vec<u8>) -> Vec<u8> {
    // A line that is only a name and a reference: `/xo3 84 0 R`.
    fn entry(line: &[u8]) -> bool {
        let text = line.trim_ascii();
        let Some(rest) = text.strip_prefix(b"/") else {
            return false;
        };
        let mut words = rest.split(|byte| *byte == b' ');
        let name = words.next().unwrap_or_default();
        let number = words.next().unwrap_or_default();
        !name.is_empty()
            && name.iter().all(u8::is_ascii_alphanumeric)
            && !number.is_empty()
            && number.iter().all(u8::is_ascii_digit)
            && words.next() == Some(b"0")
            && words.next() == Some(b"R")
            && words.next().is_none()
    }
    let mut at = 0;
    while at < bytes.len() {
        // The run of entries that starts here, if one does.
        let mut lines: Vec<(usize, usize)> = Vec::new();
        let mut end = at;
        while end < bytes.len() {
            let stop = bytes[end..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(bytes.len(), |found| end + found + 1);
            // Never past a kilobyte of one line: that is a stream.
            if stop - end > 1024 || !entry(&bytes[end..stop]) || bytes[stop - 1] != b'\n' {
                break;
            }
            lines.push((end, stop));
            end = stop;
        }
        if lines.len() > 1 {
            let mut sorted: Vec<Vec<u8>> = lines
                .iter()
                .map(|(from, to)| bytes[*from..*to].to_vec())
                .collect();
            sorted.sort();
            bytes.splice(at..end, sorted.concat());
        }
        at = if lines.is_empty() {
            bytes[at..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(bytes.len(), |found| at + found + 1)
        } else {
            end
        };
    }
    bytes
}

/// The files a plan is written as, by name: the document as Markdown,
/// as lists to tick and as PDF, its pictures, each seller's order, and
/// the plan itself, which says what it was made from.
pub fn files(
    planned: &Planned,
    circuit: &Circuit,
    catalogue: &[Part],
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let plan = &planned.plan;
    let pictures = pictures(planned, circuit, catalogue, &PAPER);
    let mut files = vec![
        ("plan.md".to_owned(), plan.markdown().into_bytes()),
        ("checklist.md".to_owned(), plan.checklist().into_bytes()),
        ("plan.pdf".to_owned(), pdf(&plan.pages(&pictures, &PAPER))?),
        (
            "plan.json".to_owned(),
            format!(
                "{:#}\n",
                serde_json::to_value(plan).map_err(|error| error.to_string())?
            )
            .into_bytes(),
        ),
    ];
    for (name, picture) in &pictures {
        files.push((format!("{name}.svg"), picture.svg.clone().into_bytes()));
    }
    // What each seller is given, in the form it takes.
    if let Some(buying) = &planned.buying {
        for from in &buying.sellers {
            let Some(seller) = planned
                .sellers
                .iter()
                .find(|seller| seller.id == from.seller)
            else {
                continue;
            };
            if let Ok((_, basket)) = buying.basket(seller) {
                files.push((format!("order-{}.txt", seller.id), basket.into_bytes()));
            }
        }
    }
    Ok(files)
}

/// Whether a plan written before is still of the project: what it says
/// it was made from against what the project is now.
pub fn out_of_date(written: &str, now: &Plan) -> Result<bool, String> {
    let read: Plan =
        serde_json::from_str(written).map_err(|error| format!("this is not a plan: {error}"))?;
    Ok(read.out_of_date(&now.of))
}

/// The headings a plan's document has, for whoever reads one back.
pub fn headings() -> &'static [&'static str] {
    &HEADINGS
}

/// The units built of a project, read from a repository's database
/// without the backend.
pub fn units_of(
    repository: &crate::projects::Repository,
    project: &str,
) -> Result<Vec<daudio_core::build::Unit>, String> {
    let file = repository.database();
    if !file.exists() {
        return Ok(Vec::new());
    }
    let database = crate::db::Database::open_read_only(&file)
        .map_err(|error| format!("the database cannot be read: {error}"))?;
    database.units(project).map_err(|error| error.to_string())
}
