//! The chassis as its pane lists it: the box's look, and each thing on
//! it with where it is and how it is finished, in words and figures
//! already written out. Made from the enclosure each time; nothing here
//! is kept, and a page that shows it works none of it out.

use serde::Serialize;

use super::hardware::{KNOBS, SHAFTS};
use super::shade::{colour_of, surface_of, usual_gloss};
use super::solid::face_of;
use super::{Enclosure, FINISHES, GLOSSES, ITEM_KINDS, Item, MADE_OF, PANELS, Shape};
use crate::board::said;
use crate::circuit::Circuit;

/// A colour's three parts as it is written, `#rrggbb`.
fn written([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// How the box looks: what is said of it, and what it is drawn with
/// where nothing is said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoxLook {
    /// `125B`, or its kind and size, in words.
    pub shape: String,
    /// A standard box's name, where it is one.
    pub name: Option<String>,
    pub material: Option<String>,
    pub finish: Option<String>,
    /// The colour it is drawn in, and whether that is said or its
    /// finish's usual.
    pub colour: String,
    pub colour_said: bool,
    pub gloss: &'static str,
    pub gloss_said: bool,
}

/// One thing on a panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Thing {
    pub what: String,
    /// The piece of the drawing it is: `part:RV1`, `port:in`.
    pub key: String,
    pub kind: String,
    pub panel: String,
    /// Its middle, in micrometres from the panel's left and top as it is
    /// seen from outside, and the same two lengths written out.
    pub at: [i32; 2],
    pub place: String,
    /// What of it takes a finish (`knob`, `lamp`, `metal`), or none
    /// where nothing of it stands out of its panel.
    pub piece: Option<&'static str>,
    /// What that piece is drawn with, and whether each is said or its
    /// kind's usual.
    pub colour: Option<String>,
    pub colour_said: bool,
    pub made_of: Option<&'static str>,
    pub made_of_said: bool,
    pub gloss: Option<&'static str>,
    pub gloss_said: bool,
    /// Its finish in words, where it has one.
    pub finish: Option<String>,
    /// A control's knob and its shaft, and whether each is said or the
    /// usual one; none of a thing that is not a control.
    pub knob: Option<&'static str>,
    pub knob_said: bool,
    pub shaft: Option<&'static str>,
    pub shaft_said: bool,
}

/// One mark of the artwork.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Marked {
    pub id: String,
    /// The piece of the drawing it is: `art:title`.
    pub key: String,
    pub kind: &'static str,
    pub panel: String,
    /// Whether it is said to be a picture that may be cut, and whether
    /// its kind can be said to be one.
    pub may_be_cut: bool,
    pub can_be_cut: bool,
}

/// A panel there is, with its size in micrometres and in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Panel {
    pub name: &'static str,
    pub size: [i32; 2],
    pub said: String,
}

/// The whole listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Chassis {
    #[serde(rename = "box")]
    pub look: BoxLook,
    pub panels: Vec<Panel>,
    pub things: Vec<Thing>,
    /// The artwork's marks, in the order they are printed.
    pub marks: Vec<Marked>,
}

/// What a pane may choose among: the names the operations take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Choices {
    pub boxes: Vec<&'static str>,
    pub finishes: Vec<&'static str>,
    pub glosses: Vec<&'static str>,
    pub made_of: Vec<&'static str>,
    pub panels: Vec<&'static str>,
    /// Each kind of thing with what it is, in a line.
    pub kinds: Vec<[&'static str; 2]>,
    /// Each knob and each shaft with what it is, in a line.
    pub knobs: Vec<[&'static str; 2]>,
    pub shafts: Vec<[&'static str; 2]>,
}

/// The names there are to choose among.
pub fn choices() -> Choices {
    Choices {
        boxes: crate::board::enclosures()
            .iter()
            .map(|known| known.name)
            .collect(),
        finishes: FINISHES.to_vec(),
        glosses: GLOSSES.to_vec(),
        made_of: MADE_OF.to_vec(),
        panels: PANELS.to_vec(),
        kinds: ITEM_KINDS
            .iter()
            .map(|kind| [kind.name, kind.about])
            .collect(),
        knobs: KNOBS.iter().map(|knob| [knob.name, knob.about]).collect(),
        shafts: SHAFTS
            .iter()
            .map(|shaft| [shaft.name, shaft.about])
            .collect(),
    }
}

/// What a piece is made of, as far as its kind says.
fn made_of(role: &str) -> Option<&'static str> {
    match role {
        "knob" | "plastic" => Some("plastic"),
        "metal" | "nut" | "screw" | "iron" => Some("metal"),
        _ => None,
    }
}

fn gloss_named(name: &str) -> &'static str {
    GLOSSES
        .iter()
        .copied()
        .find(|known| *known == name)
        .unwrap_or(GLOSSES[0])
}

impl Enclosure {
    /// The chassis as its pane lists it. None without a box of a known
    /// size.
    pub fn chassis(&self, circuit: &Circuit) -> Option<Chassis> {
        let shape = self.shape.as_ref()?;
        shape.size()?;
        let model = self.model(None, 0)?;
        let finish = self.finish.as_deref();
        let wall = shape.thickness();
        let things = self
            .items
            .iter()
            .map(|item| self.thing(item, circuit, &model, wall))
            .collect();
        let body = model
            .solids
            .iter()
            .find(|solid| matches!(solid.role, "wall" | "lid"));
        let colour = body.map_or_else(
            || [0xb4, 0xb8, 0xbc],
            |solid| colour_of(solid, finish, model.colour),
        );
        Some(Chassis {
            look: BoxLook {
                shape: shape.said(),
                name: match shape {
                    Shape::Box { name } => Some(name.clone()),
                    _ => None,
                },
                material: self.material.clone(),
                finish: self.finish.clone(),
                colour: written(colour),
                colour_said: self.artwork.colour.is_some(),
                gloss: gloss_named(
                    self.gloss
                        .as_deref()
                        .unwrap_or_else(|| usual_gloss("wall", finish)),
                ),
                gloss_said: self.gloss.is_some(),
            },
            panels: shape
                .panels()
                .iter()
                .filter_map(|name| {
                    let size = shape.panel(name)?;
                    Some(Panel {
                        name: PANELS.iter().copied().find(|known| *known == *name)?,
                        size,
                        said: format!("{} by {}", said(size[0]), said(size[1])),
                    })
                })
                .collect(),
            things,
            marks: self
                .artwork
                .marks
                .iter()
                .map(|mark| Marked {
                    id: mark.id.clone(),
                    key: format!("art:{}", mark.id),
                    kind: mark.mark.kind(),
                    panel: mark.panel.clone(),
                    may_be_cut: mark.is_cut(),
                    can_be_cut: mark.mark.may_be_cut(),
                })
                .collect(),
        })
    }

    fn thing(
        &self,
        item: &Item,
        circuit: &Circuit,
        model: &super::solid::Model,
        wall: i32,
    ) -> Thing {
        // The piece that takes its finish, as the model has it: the
        // same one the solid and the picture are drawn from.
        let pieces: Vec<&super::solid::Solid> = model
            .solids
            .iter()
            .filter(|solid| solid.what.as_deref() == Some(item.what.as_str()))
            .collect();
        let piece = face_of(item, wall).and_then(|index| pieces.get(index).copied());
        let own = item.finish.clone().unwrap_or_default();
        let looks = item.look().unwrap_or_default();
        let control = item.kind == "control";
        let surface = piece.map(|solid| {
            surface_of(
                solid,
                self.finish.as_deref(),
                model.colour,
                model.gloss.as_deref(),
            )
        });
        let role = piece.map(|solid| solid.role);
        Thing {
            what: item.what.clone(),
            key: super::scene::key_of(circuit, &item.what),
            kind: item.kind.clone(),
            panel: item.panel.clone(),
            at: item.at,
            place: format!("{}, {}", said(item.at[0]), said(item.at[1])),
            piece: role,
            colour: surface.map(|surface| written(surface.colour)),
            colour_said: own.colour.is_some(),
            made_of: looks
                .made_of
                .as_deref()
                .and_then(|name| MADE_OF.iter().copied().find(|known| *known == name))
                .or_else(|| role.and_then(made_of)),
            made_of_said: own.made_of.is_some(),
            gloss: role.map(|role| {
                gloss_named(own.gloss.as_deref().unwrap_or_else(|| {
                    usual_gloss(
                        match looks.made_of.as_deref() {
                            Some("metal") => "metal",
                            Some("plastic") => "knob",
                            _ => role,
                        },
                        self.finish.as_deref(),
                    )
                }))
            }),
            gloss_said: own.gloss.is_some(),
            finish: item.finish.as_ref().map(super::Finish::said),
            knob: control.then(|| item.fitted().map_or(KNOBS[0].name, |knob| knob.name)),
            knob_said: item.knob.is_some(),
            shaft: control
                .then(|| item.shaft_of().map(|shaft| shaft.name))
                .flatten(),
            shaft_said: item.shaft.is_some(),
        }
    }
}
