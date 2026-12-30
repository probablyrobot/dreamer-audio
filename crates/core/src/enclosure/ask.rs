//! What an image model is told when it is asked for a box's artwork:
//! the words somebody said, and round them what the box is. No I/O, and
//! nobody is asked here.
//!
//! The words are the kept brief's or the ones given. What is added is
//! read from the enclosure each time: which face it is and how large,
//! what the box is and its colour, and each thing that comes through
//! the face with how wide it stands and where, as parts of the face's
//! width and height. A model places nothing to the millimetre: the
//! places are there so that the picture leaves room, and what is made
//! is looked at with the real things drawn over it before it is chosen.

use std::fmt::Write as _;

use super::Enclosure;
use crate::board::said;

/// What a picture is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// One panel.
    Panel(String),
    /// The box unfolded about its top, over these panels.
    Wrap(Vec<String>),
}

/// The panels one picture wraps while none are said.
pub const WRAPPED: [&str; 5] = ["top", "front", "back", "left", "right"];

/// A request as it is ready to be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The whole of what the model is told.
    pub prompt: String,
    /// What the picture covers, across and down, in micrometres: the
    /// panel, or the unfolded sheet.
    pub size: [i32; 2],
    /// The panels it is for.
    pub panels: Vec<String>,
}

/// What is asked for when a picture goes with the request as a
/// reference: the new one is to be close to it, and not a new idea.
/// `what` says what the reference is; `change` is what whoever asks
/// said may differ, in their words, and `brief` the kept brief's words
/// for what it is of.
pub fn like_words(what: &str, change: Option<&str>, brief: Option<&str>) -> String {
    let mut words = format!(
        "A picture is sent with this request, as image 1: {what}. Make a picture that is \
         recognisably close to it, and not a new idea. Keep from it: what it is of, where each \
         thing lies in it (the composition), its colours and how much of the picture each \
         takes, and the manner it is drawn or painted in."
    );
    match change.map(str::trim).filter(|change| !change.is_empty()) {
        Some(change) => {
            let _ = write!(
                words,
                " What may differ from it, and nothing else, in the words of whoever asks: \
                 {change}"
            );
        }
        None => words.push_str(
            " Nothing is asked to differ: make a second version by the same hand, different \
             only in small things.",
        ),
    }
    if let Some(brief) = brief.map(str::trim).filter(|brief| !brief.is_empty()) {
        let _ = write!(
            words,
            "\n\nWhat the picture is of, as it was first asked for: {brief}"
        );
    }
    words
}

fn parts_of_a_hundred(length: i32, of: i32) -> i64 {
    (100.0 * f64::from(length) / f64::from(of.max(1))).round() as i64
}

fn shape_of([w, h]: [i32; 2]) -> &'static str {
    let ratio = f64::from(w) / f64::from(h.max(1));
    if ratio > 1.05 {
        "wider than tall"
    } else if ratio < 0.95 {
        "taller than wide"
    } else {
        "square"
    }
}

impl Enclosure {
    /// The brief as words for a model, if one is kept.
    pub fn brief_words(&self) -> Option<String> {
        let brief = self.artwork.brief.as_ref()?;
        let mut words = Vec::new();
        if let Some(said) = &brief.said {
            words.push(format!("{}.", said.trim_end_matches('.')));
        }
        if let Some(subject) = &brief.subject {
            words.push(format!("The subject: {}.", subject.trim_end_matches('.')));
        }
        if let Some(mood) = &brief.mood {
            words.push(format!("The mood: {}.", mood.trim_end_matches('.')));
        }
        if let Some(dominant) = &brief.dominant {
            words.push(format!(
                "The colour that takes most of the picture: {dominant}."
            ));
        }
        Some(words.join(" ")).filter(|words| !words.is_empty())
    }

    /// The box in a sentence, for a model: what it is, and its colour.
    fn made_as(&self) -> String {
        let mut text = self
            .shape
            .as_ref()
            .map_or_else(|| "a box".to_owned(), |shape| shape.said());
        if let Some(finish) = &self.finish {
            let _ = write!(
                text,
                ", {}",
                match finish.as_str() {
                    "bare" => "left bare",
                    "painted" => "painted",
                    "powder" => "powder coated",
                    "anodised" => "anodised",
                    "varnished" => "varnished",
                    other => other,
                }
            );
        }
        let _ = write!(text, ", of the colour {}", self.colour());
        text
    }

    /// What stands on a panel, each as a line: how wide it is outside
    /// the panel and where its middle is, by `place`. What covers
    /// nothing outside (a vent, a plain hole) is counted and not listed.
    fn standing(&self, panel: &str, place: &dyn Fn([i32; 2]) -> String) -> (Vec<String>, usize) {
        let mut lines = Vec::new();
        let mut plain = 0;
        for item in self.items.iter().filter(|item| item.panel == panel) {
            let across = item.cover().max(item.drill());
            if item.cover() == 0 {
                plain += 1;
                continue;
            }
            let what = item.outside().map_or_else(
                || "nut and washer".to_owned(),
                |outside| outside.what.to_owned(),
            );
            lines.push(format!(
                "- a place {} across for a {}'s {what}, its middle {}",
                said(across),
                item.kind,
                place(item.at)
            ));
        }
        (lines, plain)
    }

    /// What a model is told for a picture of a panel, or of the box
    /// unfolded, round these words.
    pub fn asked(&self, target: &Target, words: &str) -> Result<Asked, String> {
        let shape = self.shape.as_ref().ok_or(
            "there is no box yet to make a picture for: `daudio enclosure box` gives it one",
        )?;
        let words = words.trim();
        if words.is_empty() {
            return Err(
                "say what the picture is of: with --prompt, or keep a brief first (`daudio \
                 enclosure art brief --said \"...\"`)"
                    .to_owned(),
            );
        }
        let no_letters = "No letters, words, figures or logos anywhere in it: the names of the \
                          controls are printed over the picture afterwards.";
        match target {
            Target::Panel(panel) => {
                let [w, h] = shape.panel_or_refuse(panel)?;
                let mut prompt = format!(
                    "Flat artwork to be printed on one face of the case of an electronic \
                     device, seen straight on and filling the whole picture from edge to edge. \
                     It is the print itself and not a photograph of the device: no box, no \
                     perspective, no frame, no border, no shadow, and no knobs, sockets or \
                     switches drawn.\n\n{words}\n\nThe face is the {panel} of {}. It is {} by \
                     {}, {}.\n",
                    self.made_as(),
                    said(w),
                    said(h),
                    shape_of([w, h])
                );
                let (lines, plain) = self.standing(panel, &|at| {
                    format!(
                        "{} % across from the left and {} % down from the top",
                        parts_of_a_hundred(at[0], w),
                        parts_of_a_hundred(at[1], h)
                    )
                });
                if lines.is_empty() {
                    prompt.push_str("Nothing stands on this face.\n");
                } else {
                    let _ = writeln!(
                        prompt,
                        "Real parts are mounted through this face afterwards and hide the \
                         picture where they stand. Keep what has to be seen clear of these \
                         places, and paint the picture straight through them: do not draw, \
                         mark, outline or darken the places themselves.\n{}",
                        lines.join("\n")
                    );
                }
                if plain > 0 {
                    let _ = writeln!(
                        prompt,
                        "{plain} more {} cut through it, which the picture is simply missing at.",
                        if plain == 1 {
                            "opening is"
                        } else {
                            "openings are"
                        }
                    );
                }
                prompt.push_str(no_letters);
                Ok(Asked {
                    prompt,
                    size: [w, h],
                    panels: vec![panel.clone()],
                })
            }
            Target::Wrap(over) => {
                let over: Vec<String> = if over.is_empty() {
                    WRAPPED
                        .iter()
                        .filter(|panel| shape.panels().contains(panel))
                        .map(|panel| (*panel).to_owned())
                        .collect()
                } else {
                    over.clone()
                };
                if !over.iter().any(|panel| panel == "top") {
                    return Err(
                        "a picture wraps the box about its top: the top is one of its panels"
                            .to_owned(),
                    );
                }
                let unfolded = self.unfolded(&over)?;
                let [sw, sh] = unfolded.size;
                let mut prompt = format!(
                    "Flat artwork to be printed all round the case of an electronic device, \
                     which is unfolded flat for it: the top face in the middle of the sheet and \
                     each side joined to the top's edge it folds down from. One continuous \
                     picture over the whole sheet, seen straight on and filling it from edge to \
                     edge, so that lines and shapes run on across the folds. It is the print \
                     itself and not a photograph of the device: no box, no perspective, no \
                     frame, no border, no shadow, and no knobs, sockets or switches \
                     drawn.\n\n{words}\n\nThe case is {}. The sheet is {} by {}, {}.\n",
                    self.made_as(),
                    said(sw),
                    said(sh),
                    shape_of([sw, sh])
                );
                let mut top = [0, 0];
                for (panel, [x, y, w, h], _) in &unfolded.panels {
                    if panel == "top" {
                        top = [*x, *y];
                    }
                    let _ = writeln!(
                        prompt,
                        "- the {panel} is the part from {} % to {} % across and from {} % to {} \
                         % down",
                        parts_of_a_hundred(*x, sw),
                        parts_of_a_hundred(x + w, sw),
                        parts_of_a_hundred(*y, sh),
                        parts_of_a_hundred(y + h, sh)
                    );
                }
                if unfolded.panels.len() > 1 {
                    prompt.push_str(
                        "These parts are said only so that the picture is composed for them. \
                         Neither the faces nor the folds between them are to be seen in it: \
                         draw no lines, rectangles, outlines or changes of ground where they \
                         are.\n",
                    );
                }
                if over.iter().any(|panel| panel == "left" || panel == "right")
                    && over.iter().any(|panel| panel == "front" || panel == "back")
                {
                    prompt.push_str(
                        "The corners of the sheet are on no face and are cut away: let the \
                         picture run on through them, with nothing that matters there.\n",
                    );
                }
                let (lines, _) = self.standing("top", &|at| {
                    format!(
                        "{} % across the sheet and {} % down it",
                        parts_of_a_hundred(top[0] + at[0], sw),
                        parts_of_a_hundred(top[1] + at[1], sh)
                    )
                });
                if !lines.is_empty() {
                    let _ = writeln!(
                        prompt,
                        "Real parts are mounted through the top afterwards and hide the \
                         picture where they stand. Keep what has to be seen clear of these \
                         places, and paint the picture straight through them: do not draw, \
                         mark, outline or darken the places themselves.\n{}",
                        lines.join("\n")
                    );
                }
                let sides: Vec<String> = over
                    .iter()
                    .filter(|panel| *panel != "top")
                    .filter_map(|panel| {
                        let count = self
                            .items
                            .iter()
                            .filter(|item| &item.panel == panel)
                            .count();
                        (count > 0).then(|| {
                            format!(
                                "{count} {} through the {panel}",
                                if count == 1 { "part" } else { "parts" }
                            )
                        })
                    })
                    .collect();
                if !sides.is_empty() {
                    let _ = writeln!(
                        prompt,
                        "Parts come through the sides too ({}): keep the sides to what loses \
                         nothing by being covered in places, and draw nothing of those parts.",
                        sides.join(", ")
                    );
                }
                prompt.push_str(no_letters);
                Ok(Asked {
                    prompt,
                    size: [sw, sh],
                    panels: over,
                })
            }
        }
    }
}
