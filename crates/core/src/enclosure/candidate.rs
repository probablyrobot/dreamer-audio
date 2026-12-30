//! Pictures made for a box that are not on it yet: the candidates.
//!
//! A picture an image model made is kept with who made it, with which
//! model, from which words and when, and lies on no panel until it is
//! chosen. Choosing one lays its picture on its panel as a mark like any
//! other (`generated-PANEL`, a picture of pixels), held to the same
//! checks; the others stay until they are discarded, and a chosen one
//! is taken off again by choosing it back. Which candidate is the
//! chosen one is read from the marks each time and kept nowhere.
//!
//! Nothing here asks a model or reads a file: the pictures are given by
//! whoever read the project. That one keeps a chosen candidate, with its
//! picture, among what the project's repository versions, and the others
//! in a folder it ignores.

use serde::{Deserialize, Serialize};

use super::art::{Drawn, Mark, is_picture_name};
use super::{Enclosure, PANELS};

/// How many candidates a box keeps: ours, so that a project does not
/// fill with pictures nobody looks at.
pub const MOST: usize = 24;
/// The longest prompt that is kept with a candidate, in characters.
pub const PROMPT_MOST: usize = 8_000;

/// One panel's picture of a candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Side {
    pub panel: String,
    /// Its file's name: in the project's `art/` while it is on the box,
    /// in `art/candidates/` while it is not.
    pub file: String,
    pub pixels: [u32; 2],
}

/// A picture, or one picture cut into the sides of a box, that somebody
/// made for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    /// `g1`, `g2`: given when it is kept, and never given again while
    /// it is there.
    pub id: String,
    /// One side for a panel's picture, several for one that wraps.
    pub sides: Vec<Side>,
    /// Who made it: `openai`, `bfl`.
    pub by: String,
    pub model: String,
    /// What the model was sent, as it was sent.
    pub prompt: String,
    /// When, as `2026-12-29T14:03:11Z`.
    pub made: String,
    /// The reference picture that went with the prompt, by the name it
    /// was given with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub like: Option<String>,
}

/// The name of the mark a chosen candidate's picture is on a panel.
pub fn mark_of(panel: &str) -> String {
    format!("generated-{panel}")
}

/// Whether a text is a moment as a candidate keeps it.
pub fn is_moment(text: &str) -> bool {
    let shape = b"0000-00-00T00:00:00Z";
    text.len() == shape.len()
        && text.bytes().zip(shape).all(|(got, want)| match want {
            b'0' => got.is_ascii_digit(),
            want => got == *want,
        })
}

fn is_id(id: &str) -> bool {
    id.strip_prefix('g').is_some_and(|number| {
        !number.is_empty()
            && number.len() <= 6
            && !number.starts_with('0')
            && number.bytes().all(|b| b.is_ascii_digit())
    })
}

impl Candidate {
    /// What it is for: `the top`, or `the top, front and back, as one
    /// picture wrapped`.
    pub fn of(&self) -> String {
        let panels: Vec<&str> = self.sides.iter().map(|side| side.panel.as_str()).collect();
        match panels.as_slice() {
            [one] => format!("the {one}"),
            [first @ .., last] => {
                format!(
                    "the {} and {last}, as one picture wrapped",
                    first.join(", ")
                )
            }
            [] => "no panel".to_owned(),
        }
    }

    /// Who made it, in a few words.
    pub fn maker(&self) -> String {
        format!("{} ({})", self.by, self.model)
    }
}

impl Enclosure {
    /// A candidate by its name, or why not.
    pub fn candidate(&self, id: &str) -> Result<&Candidate, String> {
        self.candidates
            .iter()
            .find(|known| known.id == id)
            .ok_or_else(|| {
                if self.candidates.is_empty() {
                    format!(
                        "there is no candidate `{id}`: the box has none (`daudio enclosure art \
                         generate` makes one)"
                    )
                } else {
                    format!(
                        "there is no candidate `{id}`; there are: {}",
                        self.candidates
                            .iter()
                            .map(|known| known.id.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            })
    }

    /// Whether a candidate is the one on the box: each of its sides is
    /// the picture of its panel's `generated` mark.
    pub fn is_chosen(&self, candidate: &Candidate) -> bool {
        !candidate.sides.is_empty()
            && candidate.sides.iter().all(|side| {
                self.artwork.marks.iter().any(|mark| {
                    mark.panel == side.panel
                        && mark.id == mark_of(&side.panel)
                        && matches!(&mark.mark, Drawn::Image { file, .. } if *file == side.file)
                })
            })
    }

    /// The name the next candidate gets: one more than the highest
    /// there is.
    pub(super) fn next_candidate(&self) -> String {
        let highest = self
            .candidates
            .iter()
            .filter_map(|known| known.id.strip_prefix('g')?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        format!("g{}", highest + 1)
    }

    /// The box as it would be with a candidate chosen: to look at, and
    /// kept nowhere.
    pub fn chosen_with(&self, id: &str) -> Result<Self, String> {
        let mut tried = self.clone();
        tried.with_chosen(id)?;
        Ok(tried)
    }

    /// The same box with a candidate laid on it, and what that did.
    pub(super) fn with_chosen(&mut self, id: &str) -> Result<String, String> {
        let candidate = self.candidate(id)?.clone();
        let shape = self.shape.as_ref().ok_or("there is no box yet")?;
        for side in &candidate.sides {
            shape.panel_or_refuse(&side.panel)?;
            if !self.images.contains_key(&side.file) {
                return Err(format!(
                    "the picture of the candidate {id} is not among the project's ({}): it \
                     cannot be laid on the box; discard it and make another",
                    side.file
                ));
            }
        }
        let mut over = Vec::new();
        for side in &candidate.sides {
            let name = mark_of(&side.panel);
            let made = Mark {
                may_be_cut: false,
                id: name.clone(),
                panel: side.panel.clone(),
                colour: None,
                mark: Drawn::Image {
                    file: side.file.clone(),
                    pixels: side.pixels,
                    at: None,
                    size: None,
                    source: format!("candidate {id}, by {}", candidate.by),
                },
            };
            if let Some(known) = self.artwork.marks.iter_mut().find(|mark| mark.id == name) {
                *known = made;
                continue;
            }
            // Over whatever else covers its panel, so that it is the
            // one seen, and under everything that lets it through.
            let covering: Vec<usize> = self
                .artwork
                .marks
                .iter()
                .enumerate()
                .filter(|(_, mark)| mark.panel == side.panel && mark.mark.covers())
                .map(|(at, _)| at)
                .collect();
            over.extend(
                covering
                    .iter()
                    .map(|at| format!("`{}`", self.artwork.marks[*at].id)),
            );
            let at = covering.last().map_or_else(
                || {
                    self.artwork
                        .marks
                        .iter()
                        .position(|mark| !mark.mark.covers())
                        .unwrap_or(self.artwork.marks.len())
                },
                |last| last + 1,
            );
            self.artwork.marks.insert(at, made);
        }
        Ok(format!(
            "the candidate {id}, by {}, is now the picture of {}{}: it is part of the project, \
             in its `art/`, and is versioned with it; choosing it back takes it off again",
            candidate.maker(),
            candidate.of(),
            if over.is_empty() {
                String::new()
            } else {
                format!(", over {} which is no longer seen", over.join(", "))
            }
        ))
    }

    /// What is wrong with the candidates as they are written.
    pub(super) fn candidate_problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        if self.candidates.len() > MOST {
            found.push(format!(
                "a box keeps at most {MOST} candidates, a limit of ours: discard one first \
                 (`daudio enclosure art discard`)"
            ));
        }
        let line = |text: &str, most: usize| {
            !text.is_empty() && text.chars().count() <= most && !text.chars().any(char::is_control)
        };
        for (index, candidate) in self.candidates.iter().enumerate() {
            let id = &candidate.id;
            if !is_id(id) {
                found.push(format!(
                    "a candidate's name is `g` and a number: not `{id}`"
                ));
            }
            if self.candidates[..index].iter().any(|known| &known.id == id) {
                found.push(format!("two candidates are called `{id}`"));
            }
            let sides_fine = !candidate.sides.is_empty()
                && candidate.sides.iter().enumerate().all(|(at, side)| {
                    PANELS.contains(&side.panel.as_str())
                        && is_picture_name(&side.file)
                        && side.pixels.iter().all(|px| (1..=20_000).contains(px))
                        && !candidate.sides[..at]
                            .iter()
                            .any(|known| known.panel == side.panel)
                });
            let prompt_fine = !candidate.prompt.trim().is_empty()
                && candidate.prompt.chars().count() <= PROMPT_MOST
                && !candidate
                    .prompt
                    .chars()
                    .any(|c| c.is_control() && c != '\n');
            if !sides_fine
                || !prompt_fine
                || !line(&candidate.by, 24)
                || !line(&candidate.model, 80)
                || !is_moment(&candidate.made)
                || candidate
                    .like
                    .as_deref()
                    .is_some_and(|like| !line(like, 120))
            {
                found.push(format!(
                    "the candidate `{id}` is not written as one: it has a picture of the \
                     project's for each of its panels, who made it, the model, the \
                     prompt (at most {PROMPT_MOST} characters) and the moment as \
                     2026-12-29T14:03:11Z"
                ));
            }
        }
        found
    }

    /// How many pixels to an inch a candidate's picture comes to on its
    /// panel, by the same rule as a picture that is on it.
    pub fn candidate_ppi(&self, side: &Side) -> Option<f64> {
        let [w, h] = self.shape.as_ref()?.panel(&side.panel)?;
        let per_pixel = (f64::from(w) / f64::from(side.pixels[0]))
            .max(f64::from(h) / f64::from(side.pixels[1]))
            / 1000.0;
        Some(25.4 / per_pixel)
    }

    /// A candidate in a line, for a pane: what it is for, who made it,
    /// and how fine it comes to there.
    pub fn candidate_said(&self, candidate: &Candidate) -> String {
        let fine = candidate
            .sides
            .iter()
            .filter_map(|side| self.candidate_ppi(side))
            .fold(f64::INFINITY, f64::min);
        format!(
            "for {}, by {}{}",
            candidate.of(),
            candidate.maker(),
            if fine.is_finite() {
                format!(", {fine:.0} pixels to an inch")
            } else {
                String::new()
            }
        )
    }

    /// The candidates as they are said: each with what it is for, who
    /// made it and when, how fine it is on its panel, and whether it is
    /// the one on the box.
    pub fn candidates_text(&self) -> String {
        if self.candidates.is_empty() {
            return "no candidate is kept: `daudio enclosure art generate` asks an image model \
                    for one\n"
                .to_owned();
        }
        let mut text = String::new();
        for candidate in &self.candidates {
            let fine: Vec<String> = candidate
                .sides
                .iter()
                .map(|side| {
                    format!(
                        "{} by {} pixels{}",
                        side.pixels[0],
                        side.pixels[1],
                        self.candidate_ppi(side)
                            .map_or_else(String::new, |ppi| format!(
                                ", {ppi:.0} to an inch on the {}",
                                side.panel
                            ))
                    )
                })
                .collect();
            text.push_str(&format!(
                "{}{}: for {}, by {}, {}; {}\n",
                candidate.id,
                if self.is_chosen(candidate) {
                    " (chosen)"
                } else {
                    ""
                },
                candidate.of(),
                candidate.maker(),
                candidate.made,
                fine.join("; ")
            ));
            if let Some(like) = &candidate.like {
                text.push_str(&format!("    with the picture {like} beside the prompt\n"));
            }
            let first = candidate.prompt.lines().next().unwrap_or_default();
            let cut: String = first.chars().take(160).collect();
            text.push_str(&format!(
                "    prompt: {cut}{}\n",
                if cut.len() < candidate.prompt.len() {
                    " ..."
                } else {
                    ""
                }
            ));
        }
        text
    }
}
