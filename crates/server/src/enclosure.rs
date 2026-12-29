//! The box a project's circuit lives in (`daudio_core::enclosure`):
//! `enclosure.json`, which only this module writes, and what is left to
//! do and wrong with it, read against the project's circuit, its board
//! and the catalogue's materials each time.

use std::fmt;
use std::fs;
use std::path::Path;

use daudio_core::board::Board;
use daudio_core::circuit::Circuit;
use daudio_core::enclosure::{Check, Enclosure, EnclosureOp, FILE};
use daudio_core::parts::Part;

use std::sync::Arc;

use daudio_core::enclosure::art::{self, Drawn, Mark, is_picture_name};
use daudio_core::enclosure::candidate::Side;
use daudio_core::enclosure::paint;

use crate::boards;
use crate::circuits::write_whole;

/// Why an enclosure was not changed, or not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnclosureError {
    Refused(String),
    Io(String),
}

impl EnclosureError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for EnclosureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(problem) | Self::Io(problem) => write!(f, "{problem}"),
        }
    }
}

impl std::error::Error for EnclosureError {}

/// A project's enclosure. No file is no box yet.
pub fn kept(directory: &Path) -> Result<Enclosure, EnclosureError> {
    let file = directory.join(FILE);
    match fs::read_to_string(&file) {
        Ok(text) => Enclosure::from_json(&text)
            .map(|mut read| {
                // The pictures kept for its artwork, each only if it is
                // what its name says: one just brought in is there for
                // the change that places it.
                let mut names: Vec<String> = fs::read_dir(directory.join(ART))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .filter(|name| is_picture_name(name))
                    .collect();
                names.sort();
                for name in names {
                    if let Ok(bytes) = fs::read(directory.join(ART).join(&name))
                        && bytes.len() <= LARGEST
                        && name.starts_with(&crate::build::sha256(&bytes)[..16])
                    {
                        read.images.insert(name, Arc::new(bytes));
                    }
                }
                read
            })
            .map_err(|problem| EnclosureError::Io(format!("{}: {problem}", file.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Enclosure::new()),
        Err(error) => Err(EnclosureError::Io(format!("{}: {error}", file.display()))),
    }
}

/// Where a project keeps the pictures its artwork places.
pub const ART: &str = "art";
/// The largest picture that is kept.
pub const LARGEST: usize = 20_000_000;

/// Keeps a picture in a project's `art/`, under the first of its hash
/// and what it is, and gives the mark that places it over a panel: a
/// PNG or a JPEG, read as far as its head says its size. The same
/// picture is the same file, written once.
pub fn keep_picture(directory: &Path, bytes: &[u8], source: &str) -> Result<Drawn, EnclosureError> {
    if bytes.len() > LARGEST {
        return Err(EnclosureError::Refused(
            "the picture is over 20 MB: too much to keep with a project".to_owned(),
        ));
    }
    let (kind, pixels) = paint::picture_of(bytes).map_err(EnclosureError::Refused)?;
    let name = format!("{}.{kind}", &crate::build::sha256(bytes)[..16]);
    let folder = directory.join(ART);
    let file = folder.join(&name);
    if fs::read(&file).ok().as_deref() != Some(bytes) {
        let io = |error: std::io::Error| EnclosureError::Io(format!("{}: {error}", file.display()));
        fs::create_dir_all(&folder).map_err(io)?;
        // Whole or not at all: beside it first, then in its place.
        let beside = folder.join(format!(".{name}.part"));
        fs::write(&beside, bytes).map_err(io)?;
        fs::rename(&beside, &file).map_err(io)?;
    }
    Ok(Drawn::Image {
        file: name,
        pixels,
        at: None,
        size: None,
        source: source
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect(),
    })
}

/// A picture somebody made, kept as the sides of a candidate: for one
/// panel the picture as it is, and for several the picture cut into
/// each panel's part of the box unfolded, each turned as its side is.
/// The files are written; the candidate is kept by the operation
/// `art_candidate`.
pub fn candidate_sides(
    directory: &Path,
    enclosure: &Enclosure,
    panels: &[String],
    bytes: &[u8],
    source: &str,
) -> Result<Vec<Side>, EnclosureError> {
    let side = |panel: &str, bytes: &[u8]| -> Result<Side, EnclosureError> {
        match keep_picture(directory, bytes, source)? {
            Drawn::Image { file, pixels, .. } => Ok(Side {
                panel: panel.to_owned(),
                file,
                pixels,
            }),
            _ => unreachable!("a kept picture is an image"),
        }
    };
    if let [panel] = panels {
        return Ok(vec![side(panel, bytes)?]);
    }
    if bytes.len() > LARGEST {
        return Err(EnclosureError::Refused(
            "the picture is over 20 MB: too much to keep with a project".to_owned(),
        ));
    }
    let (kind, [wide, high]) = paint::picture_of(bytes).map_err(EnclosureError::Refused)?;
    let whole = |pixels: u32| i32::try_from(u64::from(pixels) * 1000).ok();
    let (Some(across), Some(down)) = (whole(wide), whole(high)) else {
        return Err(EnclosureError::Refused(
            "the picture is too large to cut into sides".to_owned(),
        ));
    };
    let placed = enclosure
        .wrap([0, 0, across, down], panels)
        .map_err(EnclosureError::Refused)?;
    let kind = if kind == "png" { "png" } else { "jpeg" };
    let href = format!("data:image/{kind};base64,{}", paint::base64(bytes));
    let mut sides = Vec::new();
    for (panel, window, turn) in placed {
        let [x, y, w, h] = window.map(|thousandth| f64::from(thousandth) / 1000.0);
        let quarter = matches!(turn.rem_euclid(360), 90 | 270);
        let (out_w, out_h) = if quarter { (h, w) } else { (w, h) };
        let (out_w, out_h) = (out_w.round().max(1.0), out_h.round().max(1.0));
        // As a wrapped painting is turned on its side.
        let (turned, [inner_w, inner_h]) = match turn.rem_euclid(360) {
            90 => (format!("translate({out_w} 0) rotate(90)"), [out_h, out_w]),
            180 => (
                format!("translate({out_w} {out_h}) rotate(180)"),
                [out_w, out_h],
            ),
            270 => (format!("translate(0 {out_h}) rotate(-90)"), [out_h, out_w]),
            _ => (String::new(), [out_w, out_h]),
        };
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{out_w}\" height=\"{out_h}\" \
             viewBox=\"0 0 {out_w} {out_h}\"><g transform=\"{turned}\"><svg width=\"{inner_w}\" \
             height=\"{inner_h}\" viewBox=\"{x} {y} {w} {h}\" preserveAspectRatio=\"none\">\
             <image width=\"{wide}\" height=\"{high}\" href=\"{href}\"/></svg></g></svg>"
        );
        let cut = (|| -> Result<Vec<u8>, String> {
            let tree = crate::render::tree(&svg)?;
            let mut pixels = resvg::tiny_skia::Pixmap::new(out_w as u32, out_h as u32)
                .ok_or("a side of the picture cannot be made")?;
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::identity(),
                &mut pixels.as_mut(),
            );
            pixels
                .encode_png()
                .map_err(|error| format!("a side of the picture cannot be written: {error}"))
        })()
        .map_err(EnclosureError::Io)?;
        sides.push(side(&panel, &cut)?);
    }
    Ok(sides)
}

/// How a candidate would stand: the box shaded with the candidate's
/// picture on it and the real things over it, seen from where its panel
/// faces, or from in front and above where it wraps several. Nothing is
/// kept.
pub fn candidate_look(
    directory: &Path,
    enclosure: &Enclosure,
    id: &str,
    size: [u32; 2],
    ground: [u8; 3],
) -> Result<crate::render::Png, EnclosureError> {
    use daudio_core::enclosure::shade::{LOOKS, Look};
    let tried = enclosure.chosen_with(id).map_err(EnclosureError::Refused)?;
    let candidate = tried.candidate(id).map_err(EnclosureError::Refused)?;
    let orbit = match candidate.sides.as_slice() {
        [one] => LOOKS
            .iter()
            .find(|(name, _)| *name == one.panel)
            .map_or(LOOKS[0].1, |(_, orbit)| *orbit),
        _ => LOOKS[0].1,
    };
    let model = tried
        .model(board(directory).as_ref(), 0)
        .ok_or_else(|| EnclosureError::Refused("there is no box of a known size yet".to_owned()))?;
    crate::render::shaded(
        &model,
        &Look {
            orbit,
            ..Look::default()
        },
        size,
        tried.finish.as_deref(),
        ground,
    )
    .map_err(EnclosureError::Io)
}

/// How many pixels to a millimetre a panel is looked at with, to
/// measure it.
const LOOKED: f64 = 4.0;
/// How much of what is under a mark may be too like its ink before it
/// is said not to be read: ours.
pub const UNREAD: f64 = 0.25;

/// What was seen of an enclosure's artwork by drawing it: how much of
/// what is seen each family of colour takes, and which words cannot be
/// read against a painting.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Seen {
    /// Each panel with artwork, and its families from the most, as
    /// parts of one.
    pub panels: Vec<(String, Vec<(&'static str, f64)>)>,
    /// The same over all of them together.
    pub all: Vec<(&'static str, f64)>,
    pub faults: Vec<String>,
    pub notes: Vec<String>,
}

impl Seen {
    /// The family that takes most.
    pub fn dominant(&self) -> Option<(&'static str, f64)> {
        self.all.first().copied()
    }

    /// As it is said.
    pub fn text(&self) -> String {
        let line = |shares: &[(&'static str, f64)]| {
            shares
                .iter()
                .filter(|(_, share)| *share >= 0.005)
                .map(|(name, share)| format!("{name} {:.0} %", share * 100.0))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut text = String::new();
        if self.panels.is_empty() {
            return "there is no artwork to measure\n".to_owned();
        }
        text.push_str(&format!(
            "of what is seen of the artwork: {}\n",
            line(&self.all)
        ));
        if self.panels.len() > 1 {
            for (panel, shares) in &self.panels {
                text.push_str(&format!("  the {panel}: {}\n", line(shares)));
            }
        }
        for fault in &self.faults {
            text.push_str(&format!("wrong: {fault}\n"));
        }
        for note in &self.notes {
            text.push_str(&format!("{note}\n"));
        }
        text.push_str(
            "measured on a drawing of each panel at 4 pixels to a millimetre, less its holes \
             and what is under the things on it; a colour's family is a rule of ours \
             (`daudio enclosure art families`)\n",
        );
        text
    }
}

/// Draws each panel's artwork and measures it. What cannot be drawn is
/// said and not measured.
pub fn seen(enclosure: &Enclosure) -> Seen {
    let mut seen = Seen::default();
    let Some(shape) = &enclosure.shape else {
        return seen;
    };
    let hex = |text: &str| -> [u8; 3] {
        [1, 3, 5]
            .map(|at| u8::from_str_radix(text.get(at..at + 2).unwrap_or("00"), 16).unwrap_or(0))
    };
    let ground = hex(&enclosure.colour());
    let drawn = |svg: &str, [w, h]: [i32; 2]| -> Option<resvg::tiny_skia::Pixmap> {
        let tree = crate::render::tree(svg).ok()?;
        let (across, down) = (
            (f64::from(w) / 1000.0 * LOOKED).round().max(1.0) as u32,
            (f64::from(h) / 1000.0 * LOOKED).round().max(1.0) as u32,
        );
        let mut pixels = resvg::tiny_skia::Pixmap::new(across, down)?;
        pixels.fill(resvg::tiny_skia::Color::from_rgba8(
            ground[0], ground[1], ground[2], 255,
        ));
        // The drawing's own size is in millimetres at 96 to an inch.
        let scale = across as f32 / tree.size().width();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut pixels.as_mut(),
        );
        Some(pixels)
    };
    let mut total = std::collections::BTreeMap::<&'static str, u64>::new();
    for panel in enclosure.art_panels() {
        let Some(size) = shape.panel(panel) else {
            continue;
        };
        let Some(pixels) = enclosure.art_layer(panel).and_then(|svg| drawn(&svg, size)) else {
            seen.notes.push(format!(
                "the {panel}'s artwork could not be drawn, and is not measured"
            ));
            continue;
        };
        // Where nothing of it is seen: a hole, or under what is on the
        // panel.
        let hidden: Vec<([f64; 2], f64)> = enclosure
            .items
            .iter()
            .filter(|item| item.panel == panel)
            .flat_map(|item| {
                let cover = f64::from(item.cover().max(item.drill())) / 2.0;
                std::iter::once(([f64::from(item.at[0]), f64::from(item.at[1])], cover)).chain(
                    item.openings().into_iter().map(|hole| {
                        let [w, h] = hole.cut.unwrap_or([hole.drill; 2]);
                        (
                            [f64::from(hole.at[0]), f64::from(hole.at[1])],
                            f64::from(w).hypot(f64::from(h)).max(f64::from(hole.drill)) / 2.0,
                        )
                    }),
                )
            })
            .collect();
        let width = pixels.width() as usize;
        let place = |index: usize| -> [f64; 2] {
            [
                ((index % width) as f64 + 0.5) / LOOKED * 1000.0,
                ((index / width) as f64 + 0.5) / LOOKED * 1000.0,
            ]
        };
        let mut counted = std::collections::BTreeMap::<&'static str, u64>::new();
        for (index, pixel) in pixels.pixels().iter().enumerate() {
            let at = place(index);
            if hidden
                .iter()
                .any(|(middle, reach)| (at[0] - middle[0]).hypot(at[1] - middle[1]) < *reach)
            {
                continue;
            }
            *counted
                .entry(paint::family([pixel.red(), pixel.green(), pixel.blue()]))
                .or_default() += 1;
        }
        let shares = |counted: &std::collections::BTreeMap<&'static str, u64>| {
            let all: u64 = counted.values().sum();
            let mut shares: Vec<(&'static str, f64)> = counted
                .iter()
                .map(|(name, count)| (*name, *count as f64 / all.max(1) as f64))
                .collect();
            shares.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
            shares
        };
        for (name, count) in &counted {
            *total.entry(name).or_default() += count;
        }
        seen.panels.push((panel.to_owned(), shares(&counted)));
        seen.all = shares(&total);

        // A mark over a painting or a picture: what is under it, with
        // only the grounds drawn, against its ink.
        let covered = enclosure
            .artwork
            .marks
            .iter()
            .any(|mark| mark.panel == panel && mark.mark.covers());
        if !covered {
            continue;
        }
        let Some(under) = enclosure
            .art_layer_of(panel, &|mark: &Mark| mark.mark.is_ground())
            .and_then(|svg| drawn(&svg, size))
        else {
            continue;
        };
        for mark in &enclosure.artwork.marks {
            if mark.panel != panel || mark.mark.is_ground() {
                continue;
            }
            // Only what lies on the painting, not what has a plate of
            // its own colour under it: a plate is a mark too, and is
            // held to the painting itself.
            let boxes: Vec<[i32; 4]> = match &mark.mark {
                Drawn::Scale { .. } => enclosure.scale_letters(mark),
                _ => enclosure.mark_bounds(mark).into_iter().collect(),
            };
            let ink = enclosure.ink_of(mark);
            // A mark that lies on a filled plate is read against the
            // plate.
            let plate = enclosure
                .artwork
                .marks
                .iter()
                .take_while(|other| other.id != mark.id)
                .filter(|other| other.panel == panel)
                .filter(|other| {
                    matches!(
                        other.mark,
                        Drawn::Rect { width: None, .. } | Drawn::Circle { width: None, .. }
                    )
                })
                .find(|other| {
                    let Some([l, t, r, b]) = enclosure.mark_bounds(other) else {
                        return false;
                    };
                    !boxes.is_empty()
                        && boxes
                            .iter()
                            .all(|[bl, bt, br, bb]| *bl >= l && *bt >= t && *br <= r && *bb <= b)
                });
            if let Some(plate) = plate {
                let of = enclosure.ink_of(plate);
                if art::contrast(&ink, &of) < 2.5 {
                    seen.faults.push(format!(
                        "the mark `{}` is {ink} on the plate `{}` of {of}: too alike to be read",
                        mark.id, plate.id
                    ));
                }
                continue;
            }
            let (mut all, mut alike) = (0_u64, 0_u64);
            for [l, t, r, b] in &boxes {
                let px =
                    |length: i32| (f64::from(length) / 1000.0 * LOOKED).floor().max(0.0) as u32;
                for y in px(*t)..=px(*b).min(under.height().saturating_sub(1)) {
                    for x in px(*l)..=px(*r).min(under.width().saturating_sub(1)) {
                        let Some(pixel) = under.pixel(x, y) else {
                            continue;
                        };
                        let of = format!(
                            "#{:02x}{:02x}{:02x}",
                            pixel.red(),
                            pixel.green(),
                            pixel.blue()
                        );
                        all += 1;
                        if art::contrast(&ink, &of) < 2.5 {
                            alike += 1;
                        }
                    }
                }
            }
            if all > 0 && alike as f64 / all as f64 > UNREAD {
                seen.faults.push(format!(
                    "the {} `{}` cannot be read on the painting: {:.0} % of what is under it \
                     is too like its ink {ink}; give it another ink, put a plate under it (a \
                     filled `rect`), or change the painting there",
                    mark.mark.kind(),
                    mark.id,
                    100.0 * alike as f64 / all as f64
                ));
            }
        }
    }
    // The brief is held to.
    let asked = enclosure
        .artwork
        .brief
        .as_ref()
        .and_then(|brief| brief.dominant.as_deref());
    if let (Some(asked), None) = (asked, seen.dominant()) {
        seen.notes.push(format!(
            "the brief asks for {asked} to take most of what is seen, and there is no artwork \
             yet to measure"
        ));
    }
    if let Some(asked) = asked
        && let Some((most, share)) = seen.dominant()
    {
        let has = seen
            .all
            .iter()
            .find(|(name, _)| *name == asked)
            .map_or(0.0, |(_, share)| *share);
        if most == asked {
            seen.notes.push(format!(
                "{asked} takes most of what is seen, {:.0} %, as the brief asks",
                share * 100.0
            ));
        } else {
            seen.faults.push(format!(
                "the brief asks for {asked} to take most of what is seen, and {most} does: \
                 {most} {:.0} %, {asked} {:.0} %",
                share * 100.0,
                has * 100.0
            ));
        }
    }
    seen
}

/// The project's board, if it has one that reads.
pub fn board(directory: &Path) -> Option<Board> {
    boards::read(directory)
        .ok()
        .flatten()
        .map(|(_, board)| board)
}

/// The enclosure after these changes, all of them or none, and what each
/// did. Nothing is written.
pub fn changed(
    had: &Enclosure,
    circuit: &Circuit,
    board: Option<&Board>,
    catalogue: &[Part],
    ops: &[EnclosureOp],
) -> Result<(Enclosure, Vec<String>), EnclosureError> {
    let mut now = had.clone();
    let mut said = Vec::new();
    for (at, op) in ops.iter().enumerate() {
        let (next, did) = now
            .changed_by(circuit, board, catalogue, op)
            .map_err(|problem| {
                EnclosureError::Refused(if ops.len() == 1 {
                    problem
                } else {
                    format!("change {}: {problem}; nothing was changed", at + 1)
                })
            })?;
        now = next;
        said.push(did);
    }
    Ok((now, said))
}

/// Changes a project's enclosure, all of the operations or none, and
/// says what each did. Nothing is written when nothing is different.
pub fn edit(
    directory: &Path,
    circuit: &Circuit,
    catalogue: &[Part],
    ops: &[EnclosureOp],
) -> Result<Vec<String>, EnclosureError> {
    if ops.is_empty() {
        return Err(EnclosureError::Refused("no change was given".to_owned()));
    }
    let had = kept(directory)?;
    let board = board(directory);
    let (now, said) = changed(&had, circuit, board.as_ref(), catalogue, ops)?;
    let file = directory.join(FILE);
    if now != had {
        write_whole(&file, &now.to_json())
            .map_err(|error| EnclosureError::Io(format!("{}: {error}", file.display())))?;
    }
    Ok(said)
}

/// What is left to do and wrong with a project's enclosure.
pub fn check(
    directory: &Path,
    enclosure: &Enclosure,
    circuit: &Circuit,
    catalogue: &[Part],
) -> Check {
    checked(enclosure, circuit, board(directory).as_ref(), catalogue)
}

/// What is left to do and wrong with an enclosure, with what is seen of
/// its artwork by drawing it where it has a painting, a picture or a
/// brief to hold to.
pub fn checked(
    enclosure: &Enclosure,
    circuit: &Circuit,
    board: Option<&Board>,
    catalogue: &[Part],
) -> Check {
    let mut check = enclosure.check(circuit, board, catalogue);
    let looks = enclosure.artwork.brief.is_some()
        || enclosure
            .artwork
            .marks
            .iter()
            .any(|mark| mark.mark.covers());
    if looks {
        let seen = seen(enclosure);
        check.faults.extend(seen.faults);
        check.notes.extend(seen.notes);
    }
    check
}
