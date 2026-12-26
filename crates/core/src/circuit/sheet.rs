//! The two arrangements of one circuit's drawing: by stage, which is
//! what the places in the circuit's own lines are, and on a single
//! sheet, kept beside them under `single`.
//!
//! Everything that draws, lays out or judges a drawing works on a
//! circuit's own places. The single sheet is looked at, and changed,
//! by putting its places there for as long as that takes
//! ([`Circuit::arranged`]), so there is one of each of those things and
//! not two.

use serde::{Deserialize, Serialize};

use super::{Circuit, Flag, Point};

/// How a circuit's drawing is arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Arrangement {
    /// Broken into framed stages, joined by the nets' names.
    #[default]
    Staged,
    /// All of it as one drawing, the stages joined by wires.
    Single,
}

/// The arrangements, by the names a command and an operation use.
pub const ARRANGEMENTS: [&str; 2] = ["staged", "single"];

impl Arrangement {
    pub fn name(self) -> &'static str {
        match self {
            Self::Staged => "staged",
            Self::Single => "single",
        }
    }

    /// The arrangement of this name; none given is by stage.
    pub fn named(name: Option<&str>) -> Result<Self, String> {
        match name {
            None | Some("staged") => Ok(Self::Staged),
            Some("single") => Ok(Self::Single),
            Some(other) => Err(format!(
                "\"{other}\" is not an arrangement; use staged or single"
            )),
        }
    }
}

/// Where a component is in an arrangement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placed {
    #[serde(rename = "ref")]
    pub reference: String,
    pub at: Point,
    #[serde(default)]
    pub rot: u16,
    #[serde(default)]
    pub mirror: bool,
}

/// What is drawn of a net in an arrangement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawn {
    pub name: String,
    #[serde(default)]
    pub wires: Vec<[i32; 4]>,
    #[serde(default)]
    pub flags: Vec<Flag>,
}

/// Where a port or a probe is in an arrangement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Put {
    pub name: String,
    pub at: Point,
    #[serde(default)]
    pub rot: u16,
}

/// Every place of one arrangement: what a drawing has beyond the
/// circuit itself.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Places {
    #[serde(default)]
    pub components: Vec<Placed>,
    #[serde(default)]
    pub nets: Vec<Drawn>,
    #[serde(default)]
    pub ports: Vec<Put>,
    #[serde(default)]
    pub probes: Vec<Put>,
    /// Set only on a copy made by [`Circuit::arranged`]: the circuit's
    /// own places are the single sheet's there, and these the staged
    /// ones. Never in a file.
    #[serde(skip)]
    pub(crate) shown: bool,
}

impl Circuit {
    /// The places the circuit's own lines hold.
    pub(crate) fn places(&self) -> Places {
        Places {
            components: self
                .components
                .iter()
                .filter_map(|component| {
                    Some(Placed {
                        reference: component.reference.clone(),
                        at: component.at?,
                        rot: component.rot,
                        mirror: component.mirror,
                    })
                })
                .collect(),
            nets: self
                .nets
                .iter()
                .filter(|net| !net.wires.is_empty() || !net.flags.is_empty())
                .map(|net| Drawn {
                    name: net.name.clone(),
                    wires: net.wires.clone(),
                    flags: net.flags.clone(),
                })
                .collect(),
            ports: self
                .ports
                .iter()
                .filter_map(|port| {
                    Some(Put {
                        name: port.name.clone(),
                        at: port.at?,
                        rot: port.rot,
                    })
                })
                .collect(),
            probes: self
                .probes
                .iter()
                .filter_map(|probe| {
                    Some(Put {
                        name: probe.name.clone(),
                        at: probe.at?,
                        rot: 0,
                    })
                })
                .collect(),
            shown: false,
        }
    }

    /// Puts these places in the circuit's own lines, in place of the
    /// ones there. A place for something the circuit has not is left
    /// out.
    pub(crate) fn put(&mut self, places: &Places) {
        for component in &mut self.components {
            let placed = places
                .components
                .iter()
                .find(|placed| placed.reference == component.reference);
            component.at = placed.map(|placed| placed.at);
            component.rot = placed.map_or(0, |placed| placed.rot);
            component.mirror = placed.is_some_and(|placed| placed.mirror);
        }
        for net in &mut self.nets {
            let drawn = places.nets.iter().find(|drawn| drawn.name == net.name);
            net.wires = drawn.map(|drawn| drawn.wires.clone()).unwrap_or_default();
            net.flags = drawn.map(|drawn| drawn.flags.clone()).unwrap_or_default();
        }
        for port in &mut self.ports {
            let put = places.ports.iter().find(|put| put.name == port.name);
            port.at = put.map(|put| put.at);
            port.rot = put.map_or(0, |put| put.rot);
        }
        for probe in &mut self.probes {
            probe.at = places
                .probes
                .iter()
                .find(|put| put.name == probe.name)
                .map(|put| put.at);
        }
    }

    /// Which arrangement the circuit's own places are: by stage, unless
    /// this is a copy [`Self::arranged`] made for the single sheet.
    pub fn shows(&self) -> Arrangement {
        if self.single.as_ref().is_some_and(|places| places.shown) {
            Arrangement::Single
        } else {
            Arrangement::Staged
        }
    }

    /// The circuit to draw, lay out or judge in an arrangement: itself
    /// by stage, and for the single sheet a copy whose own places are
    /// that sheet's. A circuit that has no single sheet yet is given
    /// the one laying it out makes, so every circuit has that drawing;
    /// nothing is kept of it until something changes it.
    ///
    /// The copy is for looking at and for [`Self::kept_single`]. It is
    /// never written.
    pub fn arranged(&self, arrangement: Arrangement) -> Self {
        if arrangement == self.shows() {
            return self.clone();
        }
        let mut copy = self.clone();
        let mut other = copy.single.take().map(|mut places| {
            places.shown = false;
            places
        });
        let mut here = self.places();
        match arrangement {
            Arrangement::Single => {
                // With none kept, it is laid out from the staged one,
                // whose order of the parts it takes.
                match &other {
                    Some(places) => copy.put(places),
                    None => {
                        let _ = crate::layout::tidy_single(&mut copy);
                    }
                }
                here.shown = true;
                copy.single = Some(here);
            }
            Arrangement::Staged => {
                if let Some(places) = other.take() {
                    copy.put(&places);
                }
                copy.single = Some(here);
            }
        }
        copy
    }

    /// Takes the single sheet from a copy [`Self::arranged`] made, after
    /// it was changed.
    pub(crate) fn keep_single(&mut self, copy: &Self) {
        self.single = Some(copy.places());
    }

    /// Drops the single sheet's places of what the circuit no longer
    /// has: a component removed, a net nothing is on.
    pub(crate) fn sweep_single(&mut self) {
        let Some(mut places) = self.single.take() else {
            return;
        };
        let used = self.used_nets();
        places.components.retain(|placed| {
            self.components
                .iter()
                .any(|component| component.reference == placed.reference)
        });
        places.nets.retain(|drawn| {
            used.contains(&drawn.name) && self.nets.iter().any(|net| net.name == drawn.name)
        });
        places
            .ports
            .retain(|put| self.ports.iter().any(|port| port.name == put.name));
        places
            .probes
            .retain(|put| self.probes.iter().any(|probe| probe.name == put.name));
        self.single = Some(places);
    }
}
