//! Pictures of a circuit without a window: the drawing the canvas shows
//! (`daudio_core::scene`), as an SVG, a PNG or a PDF file.
//!
//! Text is set in a font found on this computer; nothing is embedded in
//! the program. A computer with no fonts gives a picture with no text.

use std::sync::{Arc, OnceLock};

use daudio_core::ProjectPath;
use daudio_core::circuit::Circuit;
use daudio_core::scene::{self, Picture, Sheet, TitleBlock};
use resvg::{tiny_skia, usvg};

use crate::git::Git;
use crate::projects::{CIRCUIT_FILE, Store};

/// The longest side a PNG may have, in pixels.
pub const LONGEST: u32 = 12_000;

/// Faces to set text in, in order of preference, for where the picture
/// asks for the system's own.
const FACES: [&str; 8] = [
    "Helvetica Neue",
    "Helvetica",
    "Arial",
    "Inter",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "FreeSans",
];

/// The fixed-width faces looked for, in order: the first that this
/// computer has sets the drawing's figures.
const MONO_FACES: [&str; 7] = [
    "Menlo",
    "SF Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Consolas",
    "Noto Sans Mono",
    "Courier New",
];

fn fonts() -> Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut fonts = usvg::fontdb::Database::new();
            fonts.load_system_fonts();
            let has = |fonts: &usvg::fontdb::Database, name: &str| {
                fonts
                    .faces()
                    .any(|face| face.families.iter().any(|(family, _)| family == name))
            };
            let face = FACES
                .iter()
                .find(|name| has(&fonts, name))
                .map(|name| (*name).to_owned())
                .or_else(|| {
                    fonts
                        .faces()
                        .next()
                        .and_then(|face| face.families.first().map(|(family, _)| family.clone()))
                });
            if let Some(face) = face {
                fonts.set_sans_serif_family(face);
            }
            // Figures, references and names are set in a fixed-width face.
            if let Some(face) = MONO_FACES.iter().find(|name| has(&fonts, name)) {
                fonts.set_monospace_family(*face);
            }
            Arc::new(fonts)
        })
        .clone()
}

pub(crate) fn tree(svg: &str) -> Result<usvg::Tree, String> {
    let options = usvg::Options {
        fontdb: fonts(),
        font_family: "sans-serif".to_owned(),
        ..usvg::Options::default()
    };
    usvg::Tree::from_str(svg, &options)
        .map_err(|error| format!("the picture cannot be read: {error}"))
}

/// A PNG and its size in pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Png {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// A picture as a PNG with `per_step` pixels to a grid step, or fewer
/// where its longest side would be over `longest` pixels.
pub fn png(picture: &Picture, per_step: f64, longest: u32) -> Result<Png, String> {
    let tree = tree(&picture.svg)?;
    let side = picture.size[0].max(picture.size[1]).max(1.0);
    let per_step = per_step.min(f64::from(longest.min(LONGEST)) / side);
    // The file's own size is ten units to a step.
    let scale = (per_step / 10.0) as f32;
    let width = (picture.size[0] * per_step).round().max(1.0) as u32;
    let height = (picture.size[1] * per_step).round().max(1.0) as u32;
    let mut pixels = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| format!("a picture of {width} by {height} pixels cannot be made"))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    let bytes = pixels
        .encode_png()
        .map_err(|error| format!("the picture cannot be written as PNG: {error}"))?;
    Ok(Png {
        bytes,
        width,
        height,
    })
}

/// A sheet drawn in millimetres as a PNG with so many pixels to a
/// millimetre, or fewer where its longest side would be over `longest`
/// pixels.
pub fn png_of_sheet(sheet: &Picture, per_mm: f64, longest: u32) -> Result<Png, String> {
    let tree = tree(&sheet.svg)?;
    let side = sheet.size[0].max(sheet.size[1]).max(1.0);
    let per_mm = per_mm.min(f64::from(longest.min(LONGEST)) / side);
    let width = (sheet.size[0] * per_mm).round().max(1.0) as u32;
    let height = (sheet.size[1] * per_mm).round().max(1.0) as u32;
    let mut pixels = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| format!("a picture of {width} by {height} pixels cannot be made"))?;
    // The drawing's own size is its millimetres at 96 to an inch.
    let scale = width as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    let bytes = pixels
        .encode_png()
        .map_err(|error| format!("the picture cannot be written as PNG: {error}"))?;
    Ok(Png {
        bytes,
        width,
        height,
    })
}

/// The solid enclosure, shaded as it is looked at, as a PNG. The
/// triangles and the shading are the core's; only the file is made here.
pub fn shaded(
    model: &daudio_core::enclosure::solid::Model,
    look: &daudio_core::enclosure::shade::Look,
    [width, height]: [u32; 2],
    finish: Option<&str>,
    ground: [u8; 3],
) -> Result<Png, String> {
    use daudio_core::enclosure::shade::{Raster, shade, surface_of};
    if !(16..=LONGEST).contains(&width) || !(16..=LONGEST).contains(&height) {
        return Err(format!(
            "a picture is 16 to {LONGEST} pixels a side, and not {width} by {height}"
        ));
    }
    let colours = |solid: &daudio_core::enclosure::solid::Solid| {
        surface_of(solid, finish, model.colour, model.gloss.as_deref())
    };
    // The artwork of each panel, as a picture fine enough for the size
    // it is seen at.
    let longest = model.size.iter().copied().max().unwrap_or(1).max(1);
    let per_mm =
        (f64::from(width.max(height)) * 2.0 / (f64::from(longest) / 1000.0)).clamp(4.0, 40.0);
    let mut art = Vec::new();
    for patch in &model.art {
        let tree = tree(&patch.svg)?;
        let side =
            |length: i32| ((f64::from(length) / 1000.0 * per_mm).round() as u32).clamp(1, 4096);
        let (wide, high) = (side(patch.size[0]), side(patch.size[1]));
        let mut pixels = tiny_skia::Pixmap::new(wide, high)
            .ok_or_else(|| format!("a picture of {wide} by {high} pixels cannot be made"))?;
        let from = tree.size();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(
                wide as f32 / from.width(),
                high as f32 / from.height(),
            ),
            &mut pixels.as_mut(),
        );
        art.push(Raster {
            width: wide,
            height: high,
            points: pixels.take(),
        });
    }
    let points = shade(model, look, [width, height], &colours, ground, &art);
    let size = tiny_skia::IntSize::from_wh(width, height)
        .ok_or_else(|| format!("a picture of {width} by {height} pixels cannot be made"))?;
    let pixels = tiny_skia::Pixmap::from_vec(points, size)
        .ok_or_else(|| "the picture's points are not its size".to_owned())?;
    let bytes = pixels
        .encode_png()
        .map_err(|error| format!("the picture cannot be written as PNG: {error}"))?;
    Ok(Png {
        bytes,
        width,
        height,
    })
}

/// A picture as a one-page PDF, its text as text.
pub fn pdf(picture: &Picture) -> Result<Vec<u8>, String> {
    let tree = tree(&picture.svg)?;
    svg2pdf::to_pdf(
        &tree,
        svg2pdf::ConversionOptions::default(),
        svg2pdf::PageOptions::default(),
    )
    .map(|bytes| settled(&bytes))
    .map_err(|error| format!("the picture cannot be written as PDF: {error}"))
}

/// A PDF with its objects numbered and written in the order they are
/// come to from its root, and the entries of each list of resources in
/// the order of their names, so that the same picture is the same
/// bytes. What writes it keeps its fonts and its resources in maps of
/// no fixed order, and numbers and writes them as they come: the same
/// objects, with other numbers in another order from one run to the
/// next. Nothing of an object is changed but its number, the numbers it
/// names others by, and where it is; a file that is not laid out as
/// that writer lays one out is given back as it was.
pub fn settled(pdf: &[u8]) -> Vec<u8> {
    fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
        hay.get(from..)?
            .windows(needle.len())
            .position(|window| window == needle)
            .map(|at| at + from)
    }
    /// A text with each `N 0 R` in it given to `seen`, and written as
    /// `seen` says.
    fn renamed(text: &str, seen: &mut dyn FnMut(usize) -> Option<usize>) -> Option<String> {
        let mut out = String::with_capacity(text.len());
        let bytes = text.as_bytes();
        let mut at = 0;
        while at < bytes.len() {
            let digits = bytes[at..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            let begins =
                at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'.');
            if digits > 0 && begins && bytes[at + digits..].starts_with(b" 0 R") {
                let after = bytes.get(at + digits + 4);
                if after.is_none_or(|b| !b.is_ascii_alphanumeric()) {
                    let number: usize = text[at..at + digits].parse().ok()?;
                    out.push_str(&format!("{} 0 R", seen(number)?));
                    at += digits + 4;
                    continue;
                }
            }
            let step = digits.max(1);
            out.push_str(&text[at..at + step]);
            at += step;
        }
        Some(out)
    }
    let made = || -> Option<Vec<u8>> {
        // The table at the end says where each object begins.
        let marked = pdf.windows(9).rposition(|window| window == b"startxref")?;
        let table: usize = std::str::from_utf8(pdf.get(marked + 9..)?)
            .ok()?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        if !pdf.get(table..)?.starts_with(b"xref\n0 ") {
            return None;
        }
        let trailer_at = find(pdf, b"trailer", table)?;
        let head = std::str::from_utf8(pdf.get(table..trailer_at)?).ok()?;
        let mut lines = head.lines().skip(1);
        let count: usize = lines.next()?.strip_prefix("0 ")?.trim().parse().ok()?;
        // Each object's number and where it begins; the first entry is
        // the head of the free list.
        let mut begins: Vec<(usize, usize)> = Vec::new();
        for (number, line) in lines.enumerate() {
            let mut fields = line.split_whitespace();
            let (at, _, kind) = (fields.next()?, fields.next()?, fields.next()?);
            if kind == "n" {
                begins.push((number, at.parse().ok()?));
            }
        }
        if begins.len() + 1 != count {
            return None;
        }
        let mut order: Vec<usize> = begins.iter().map(|(_, at)| *at).collect();
        order.sort_unstable();
        let first = *order.first()?;
        // Each object as the text before its stream, its lists of
        // resources put in the order of their names, and the rest.
        let mut objects: Vec<Option<(String, &[u8])>> = vec![None; count];
        for (number, at) in &begins {
            let end = order
                .iter()
                .find(|other| *other > at)
                .copied()
                .unwrap_or(table);
            let object = pdf.get(*at..end)?;
            let opening = format!("{number} 0 obj");
            if !object.starts_with(opening.as_bytes()) {
                return None;
            }
            let text_end = find(object, b"stream\n", 0).unwrap_or(object.len());
            let text = std::str::from_utf8(&object[opening.len()..text_end]).ok()?;
            let named = |line: &str| {
                let mut words = line.split_whitespace();
                matches!(
                    (words.next(), words.next(), words.next(), words.next(), words.next()),
                    (Some(name), Some(number), Some("0"), Some("R"), None)
                        if name.starts_with('/') && number.bytes().all(|b| b.is_ascii_digit())
                ) && line.ends_with('\n')
            };
            let mut sorted = String::with_capacity(text.len());
            let mut run: Vec<&str> = Vec::new();
            for line in text.split_inclusive('\n').chain([""]) {
                if named(line) {
                    run.push(line);
                } else {
                    run.sort_unstable();
                    run.drain(..).for_each(|line| sorted.push_str(line));
                    sorted.push_str(line);
                }
            }
            objects[*number] = Some((sorted, &object[text_end..]));
        }
        // New numbers in the order objects are come to: from what the
        // trailer names, each object's own names in the order written.
        let trailer = std::str::from_utf8(pdf.get(trailer_at..marked)?).ok()?;
        let mut numbers = vec![0_usize; count];
        let mut found: Vec<usize> = Vec::new();
        let mut waiting: Vec<usize> = Vec::new();
        renamed(trailer, &mut |old| {
            waiting.push(old);
            Some(old)
        })?;
        waiting.reverse();
        while let Some(old) = waiting.pop() {
            if old == 0 || old >= count || numbers[old] != 0 {
                continue;
            }
            found.push(old);
            numbers[old] = found.len();
            let mut named = Vec::new();
            renamed(&objects[old].as_ref()?.0, &mut |other| {
                named.push(other);
                Some(other)
            })?;
            waiting.extend(named.into_iter().rev());
        }
        // One that nothing names keeps its place after the rest.
        for (old, number) in numbers.iter_mut().enumerate().take(count).skip(1) {
            if *number == 0 {
                found.push(old);
                *number = found.len();
            }
        }
        let mut renumber = |old: usize| numbers.get(old).copied().filter(|new| *new != 0);
        let mut out = pdf.get(..first)?.to_vec();
        let mut places = Vec::with_capacity(count);
        for (new, old) in found.iter().enumerate() {
            let (text, rest) = objects[*old].as_ref()?;
            places.push(out.len());
            out.extend_from_slice(format!("{} 0 obj", new + 1).as_bytes());
            out.extend_from_slice(renamed(text, &mut renumber)?.as_bytes());
            out.extend_from_slice(rest);
        }
        let table_at = out.len();
        out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f\r\n").as_bytes());
        for place in places {
            out.extend_from_slice(format!("{place:010} 00000 n\r\n").as_bytes());
        }
        out.extend_from_slice(renamed(trailer, &mut renumber)?.as_bytes());
        out.extend_from_slice(format!("startxref\n{table_at}\n%%EOF").as_bytes());
        Some(out)
    };
    made().unwrap_or_else(|| pdf.to_vec())
}

/// A sheet drawn in millimetres as a one-page PDF at full size: a
/// millimetre of the drawing is a millimetre of the page. The drawing's
/// units are a 96th of an inch and a page's a 72nd.
pub fn pdf_full_size(sheet: &Picture) -> Result<Vec<u8>, String> {
    let tree = tree(&sheet.svg)?;
    svg2pdf::to_pdf(
        &tree,
        svg2pdf::ConversionOptions::default(),
        svg2pdf::PageOptions { dpi: 96.0 },
    )
    .map(|bytes| settled(&bytes))
    .map_err(|error| format!("the sheet cannot be written as PDF: {error}"))
}

/// The commit a project's circuit is at: its short name, and a note if
/// the file has changed since. `None` where nothing is committed.
pub fn revision(git: &Git, store: &Store, project: &ProjectPath) -> Option<String> {
    let root = store.repository().root();
    let head = git.run(root, &["rev-parse", "--short", "HEAD"]).ok()?;
    let file = store.directory(project).join(CIRCUIT_FILE);
    let changed = git
        .run(
            root,
            &[
                "status".as_ref(),
                "--porcelain".as_ref(),
                "--".as_ref(),
                file.as_os_str(),
            ],
        )
        .is_ok_and(|said| !said.trim().is_empty());
    Some(if changed {
        format!("{}, changed since", head.trim())
    } else {
        head.trim().to_owned()
    })
}

/// What a sheet of this project's circuit says in its corner: the
/// circuit's name, the project, the commit and today's date.
pub fn title_block(
    git: &Git,
    store: &Store,
    project: &ProjectPath,
    circuit: &Circuit,
    stage: Option<&str>,
) -> TitleBlock {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    title_block_on(git, store, project, circuit, stage, &today)
}

/// The same with the day given, as `2027-01-31`: for what has to be the
/// same bytes whenever it is written, which asks no clock.
pub fn title_block_on(
    git: &Git,
    store: &Store,
    project: &ProjectPath,
    circuit: &Circuit,
    stage: Option<&str>,
    day: &str,
) -> TitleBlock {
    let mut lines = vec![("project".to_owned(), project.to_string())];
    if let Some(stage) = stage {
        lines.push(("stage".to_owned(), stage.to_owned()));
    }
    lines.push((
        "revision".to_owned(),
        revision(git, store, project).unwrap_or_else(|| "not committed".to_owned()),
    ));
    lines.push(("date".to_owned(), day.to_owned()));
    TitleBlock {
        title: if circuit.name.is_empty() {
            project.to_string()
        } else {
            circuit.name.clone()
        },
        lines,
    }
}

/// The picture of a circuit, as `scene::picture` gives it.
pub fn picture(circuit: &Circuit, sheet: &Sheet<'_>) -> Result<Picture, String> {
    scene::picture(circuit, sheet)
}
