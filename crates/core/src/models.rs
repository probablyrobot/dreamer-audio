//! Device models as SPICE text: `.model` lines and `.subckt` blocks, by
//! name, with what each needs of the others.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

/// What a model is, as far as a netlist needs to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelKind {
    /// A `.model` of this SPICE type, in capitals: `D`, `NPN`, `NJF`.
    Device(String),
    /// A `.subckt` with these pins, in its order.
    Subcircuit(Vec<String>),
}

/// How far a model is to be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    /// The maker's own model of the part.
    Vendor,
    /// Fitted to measurements of a part, or of one part: a JFET's own
    /// pinch-off voltage and saturation current.
    Measured,
    /// Typical of a family of parts, and no one part's.
    #[default]
    Generic,
}

impl Trust {
    pub const ALL: [Self; 3] = [Self::Vendor, Self::Measured, Self::Generic];

    pub fn name(self) -> &'static str {
        match self {
            Self::Vendor => "vendor",
            Self::Measured => "measured",
            Self::Generic => "generic",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|trust| trust.name() == name)
    }
}

/// What is known of a model besides its text.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct About {
    /// The kinds of component it is for: `npn`, `opamp`, `triode`.
    #[serde(rename = "for")]
    pub kinds: Vec<String>,
    /// What it is, in a line.
    pub what: String,
    /// The parts it stands for: `2N5088`, `BC550C`.
    pub like: Vec<String>,
    pub trust: Trust,
    /// Where it came from: an address, a book, a file.
    pub source: String,
    /// What is known of the right to copy it.
    pub license: String,
    /// The day it was brought in, `2026-12-25`; nothing for one that
    /// comes with the app.
    pub imported: String,
    /// What else is worth knowing: what was measured, what it leaves out.
    pub note: String,
    /// Whether it comes with the app.
    pub shipped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// As written in the library.
    pub name: String,
    pub kind: ModelKind,
    /// Its lines, as written, ending in a newline.
    pub text: String,
    /// The other models its text names, in capitals.
    pub needs: Vec<String>,
    /// For a subcircuit whose pins are not in the order of our
    /// component's: for each of its pins, in its order, the component's
    /// pin that goes there, or `0` for one that is held at the ground.
    pub pins: Option<Vec<String>>,
    pub about: About,
}

/// The pins of each kind of component that is simulated from a model, in
/// the order a model of it is given them.
pub fn pins_of(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "diode" | "led" | "zener" => &["a", "k"],
        "npn" | "pnp" => &["c", "b", "e"],
        "jfet_n" | "jfet_p" | "mosfet_n" | "mosfet_p" => &["d", "g", "s"],
        "opamp" => &["+", "-", "v+", "v-", "out"],
        "triode" => &["p", "g", "k"],
        "pentode" => &["p", "g2", "g1", "k"],
        "rectifier_tube" => &["p1", "p2", "k"],
        _ => return None,
    })
}

/// The kinds of component a `.model` of a SPICE type is for.
pub fn kinds_of(device: &str) -> &'static [&'static str] {
    match device {
        "D" => &["diode", "led", "zener"],
        "NPN" => &["npn"],
        "PNP" => &["pnp"],
        "NJF" => &["jfet_n"],
        "PJF" => &["jfet_p"],
        "NMOS" => &["mosfet_n"],
        "PMOS" => &["mosfet_p"],
        _ => &[],
    }
}

/// What is wrong with a map from a subcircuit's pins to a component's,
/// if anything: `map` has an entry for each of the subcircuit's pins.
pub fn check_pins(kind: &str, has: usize, map: &[String]) -> Result<(), String> {
    let Some(ours) = pins_of(kind) else {
        return Err(format!(
            "{kind} is not a kind of component that has a model"
        ));
    };
    if map.len() != has {
        return Err(format!(
            "the subcircuit has {has} pins and the map names {}",
            map.len()
        ));
    }
    for pin in map {
        if pin != "0" && !ours.contains(&pin.as_str()) {
            return Err(format!(
                "`{pin}` is not a pin of a {kind} (it has {}); write `0` for a pin to hold at \
                 the ground",
                ours.join(", ")
            ));
        }
    }
    for pin in ours {
        match map.iter().filter(|mapped| mapped == pin).count() {
            1 => {}
            0 => return Err(format!("the map leaves out the {kind}'s pin `{pin}`")),
            _ => return Err(format!("the map names the {kind}'s pin `{pin}` twice")),
        }
    }
    Ok(())
}

impl Model {
    /// The nodes to give the model, in its order, from the nodes on the
    /// component's pins in ours.
    pub fn nodes(&self, ours: &[&str], nodes: &[String]) -> Vec<String> {
        match &self.pins {
            None => nodes.to_vec(),
            Some(map) => map
                .iter()
                .map(|pin| {
                    ours.iter()
                        .position(|own| own == pin)
                        .and_then(|at| nodes.get(at).cloned())
                        .unwrap_or_else(|| "0".to_owned())
                })
                .collect(),
        }
    }
}

/// Models by name. SPICE does not tell capitals from small letters, and
/// neither does this.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Library {
    models: BTreeMap<String, Model>,
}

/// The words of a line: letters, digits and `_`, in capitals.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_uppercase)
}

impl Library {
    /// Reads a library. A line that starts with `+` continues the one
    /// before; comments and anything outside a model are left out.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut models: BTreeMap<String, Model> = BTreeMap::new();
        // The model being read, and whether it is a subcircuit still open.
        let mut open: Option<(Model, bool)> = None;
        // What `*>` lines have said of the model that comes next.
        let mut about = About::default();
        let close = |model: Model, models: &mut BTreeMap<String, Model>| {
            let key = model.name.to_ascii_uppercase();
            if models.contains_key(&key) {
                return Err(format!("the model {} is there twice", model.name));
            }
            models.insert(key, model);
            Ok(())
        };
        for (number, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            let lower = trimmed.to_ascii_lowercase();
            let starts = |word: &str| {
                lower
                    .strip_prefix(word)
                    .is_some_and(|rest| rest.starts_with(char::is_whitespace) || rest.is_empty())
            };
            if let Some((model, true)) = &mut open {
                model.text.push_str(line);
                model.text.push('\n');
                if starts(".ends") {
                    if let Some((model, _)) = open.take() {
                        close(model, &mut models)?;
                    }
                } else if starts(".subckt") {
                    return Err(format!(
                        "line {}: a .subckt inside the .subckt {}",
                        number + 1,
                        model.name
                    ));
                }
                continue;
            }
            if trimmed.starts_with('+') {
                // More of a `.model`; of nothing, it is left out.
                if let Some((model, false)) = &mut open {
                    model.text.push_str(line);
                    model.text.push('\n');
                }
                continue;
            }
            if let Some((model, _)) = open.take() {
                close(model, &mut models)?;
            }
            if let Some(said) = trimmed.strip_prefix("*>") {
                // What is known of the model that follows.
                for part in said.split(';') {
                    let Some((key, value)) = part.split_once(':') else {
                        continue;
                    };
                    let value = value.trim();
                    let listed = || {
                        value
                            .split(',')
                            .map(|item| item.trim().to_owned())
                            .collect()
                    };
                    match key.trim() {
                        "for" => about.kinds = listed(),
                        "like" => about.like = listed(),
                        "what" => value.clone_into(&mut about.what),
                        "source" => value.clone_into(&mut about.source),
                        "license" => value.clone_into(&mut about.license),
                        "note" => value.clone_into(&mut about.note),
                        "trust" => {
                            about.trust = Trust::named(value).ok_or_else(|| {
                                format!(
                                    "line {}: `{value}` is not vendor, measured or generic",
                                    number + 1
                                )
                            })?;
                        }
                        other => {
                            return Err(format!(
                                "line {}: `{other}` is not known of a model",
                                number + 1
                            ));
                        }
                    }
                }
                continue;
            }
            if starts(".model") {
                let rest = trimmed[6..].trim_start();
                let name = rest
                    .split(|c: char| c.is_whitespace() || c == '(')
                    .next()
                    .unwrap_or_default();
                let kind = rest[name.len()..]
                    .trim_start()
                    .split(|c: char| c.is_whitespace() || c == '(')
                    .next()
                    .unwrap_or_default();
                if name.is_empty() || kind.is_empty() {
                    return Err(format!(
                        "line {}: a .model needs a name and a type",
                        number + 1
                    ));
                }
                open = Some((
                    Model {
                        name: name.to_owned(),
                        kind: ModelKind::Device(kind.to_ascii_uppercase()),
                        text: format!("{line}\n"),
                        needs: Vec::new(),
                        pins: None,
                        about: std::mem::take(&mut about),
                    },
                    false,
                ));
            } else if starts(".subckt") {
                let mut parts = trimmed[7..].split_whitespace();
                let Some(name) = parts.next() else {
                    return Err(format!("line {}: a .subckt needs a name", number + 1));
                };
                let pins = parts
                    .take_while(|part| !part.contains('=') && !part.eq_ignore_ascii_case("params:"))
                    .map(str::to_owned)
                    .collect();
                open = Some((
                    Model {
                        name: name.to_owned(),
                        kind: ModelKind::Subcircuit(pins),
                        text: format!("{line}\n"),
                        needs: Vec::new(),
                        pins: None,
                        about: std::mem::take(&mut about),
                    },
                    true,
                ));
            }
        }
        match open {
            Some((model, true)) => {
                return Err(format!("the .subckt {} has no .ends", model.name));
            }
            Some((model, false)) => close(model, &mut models)?,
            None => {}
        }
        let names: BTreeSet<String> = models.keys().cloned().collect();
        for (key, model) in &mut models {
            if model.about.kinds.is_empty()
                && let ModelKind::Device(device) = &model.kind
            {
                model.about.kinds = kinds_of(device)
                    .iter()
                    .map(|kind| (*kind).to_owned())
                    .collect();
            }
            let mut needs: BTreeSet<String> = model
                .text
                .lines()
                .filter(|line| !line.trim_start().starts_with('*'))
                .flat_map(words)
                .filter(|word| word != key && names.contains(word))
                .collect();
            model.needs = std::mem::take(&mut needs).into_iter().collect();
        }
        Ok(Self { models })
    }

    /// The models that come with the app.
    pub fn generic() -> &'static Self {
        static GENERIC: OnceLock<Library> = OnceLock::new();
        GENERIC.get_or_init(|| {
            let mut library =
                Self::parse(include_str!("../models/generic.lib")).unwrap_or_default();
            for model in library.models.values_mut() {
                model.about.shipped = true;
            }
            library
        })
    }

    /// This library and these models as well. A name that is there
    /// already is refused.
    pub fn with(&self, more: impl IntoIterator<Item = Model>) -> Result<Self, String> {
        let mut all = self.clone();
        for model in more {
            let key = model.name.to_ascii_uppercase();
            if all.models.contains_key(&key) {
                return Err(format!("the model {} is there twice", model.name));
            }
            all.models.insert(key, model);
        }
        let names: BTreeSet<String> = all.models.keys().cloned().collect();
        for (key, model) in &mut all.models {
            model.needs = model
                .text
                .lines()
                .filter(|line| !line.trim_start().starts_with('*'))
                .flat_map(words)
                .filter(|word| word != key && names.contains(word))
                .collect::<BTreeSet<String>>()
                .into_iter()
                .collect();
        }
        Ok(all)
    }

    /// Every model, by name.
    pub fn models(&self) -> impl Iterator<Item = &Model> {
        self.models.values()
    }

    /// The models that come with the app and stand for a part: the
    /// generic ones of its class.
    pub fn like(&self, part: &str) -> Vec<&Model> {
        self.models
            .values()
            .filter(|model| {
                model
                    .about
                    .like
                    .iter()
                    .any(|like| like.eq_ignore_ascii_case(part))
            })
            .collect()
    }

    pub fn get(&self, name: &str) -> Option<&Model> {
        self.models.get(&name.to_ascii_uppercase())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.models.values().map(|model| model.name.as_str())
    }

    /// These models and all they need, each once, by name.
    pub fn with_needs<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Vec<&Model> {
        let mut wanted: BTreeSet<String> = BTreeSet::new();
        let mut next: Vec<String> = names.into_iter().map(str::to_ascii_uppercase).collect();
        while let Some(name) = next.pop() {
            let Some(model) = self.models.get(&name) else {
                continue;
            };
            if wanted.insert(name) {
                next.extend(model.needs.iter().cloned());
            }
        }
        wanted.iter().map(|name| &self.models[name]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generic_library_reads_with_what_each_model_needs() {
        let library = Library::generic();
        let npn = library.get("qn_small").unwrap();
        assert_eq!(npn.kind, ModelKind::Device("NPN".to_owned()));
        // Both of its lines.
        assert_eq!(npn.text.lines().count(), 2);
        assert!(npn.needs.is_empty());
        let opamp = library.get("OPAMP_AUDIO").unwrap();
        assert_eq!(
            opamp.kind,
            ModelKind::Subcircuit(
                ["inp", "inn", "vp", "vn", "out"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
        assert_eq!(opamp.needs, ["D_CLAMP"]);
        assert!(
            opamp.text.starts_with(".subckt OPAMP_AUDIO")
                && opamp.text.ends_with(".ends OPAMP_AUDIO\n")
        );
        let names: Vec<&str> = library
            .with_needs(["TRIODE_12AX7", "opamp_audio", "TRIODE_12AX7", "NOT_THERE"])
            .iter()
            .map(|model| model.name.as_str())
            .collect();
        assert_eq!(names, ["D_CLAMP", "D_GRID", "OPAMP_AUDIO", "TRIODE_12AX7"]);
    }

    #[test]
    fn what_is_known_of_a_model_is_read_from_the_lines_before_it() {
        let library = Library::parse(
            "*> for: opamp; what: an op-amp, one half; like: TL072, TL074; trust: vendor\n\
             *> source: https://example.com/a.lib; license: theirs; note: no noise\n\
             .subckt A 1 2 3 4 5\n.ends\n\
             .model B NPN(BF=100)\n\
             .model C SW(RON=1)\n",
        )
        .unwrap();
        let a = &library.get("a").unwrap().about;
        assert_eq!(a.kinds, ["opamp"]);
        assert_eq!(a.what, "an op-amp, one half");
        assert_eq!(a.like, ["TL072", "TL074"]);
        assert_eq!(a.trust, Trust::Vendor);
        assert_eq!(a.source, "https://example.com/a.lib");
        assert_eq!(
            (a.license.as_str(), a.note.as_str()),
            ("theirs", "no noise")
        );
        assert!(!a.shipped);
        // Said of A only; a .model is for what its type is for.
        let b = &library.get("B").unwrap().about;
        assert_eq!(
            (b.kinds.as_slice(), b.what.as_str()),
            (&["npn".to_owned()][..], "")
        );
        assert_eq!(b.trust, Trust::Generic);
        assert!(library.get("C").unwrap().about.kinds.is_empty());
        assert_eq!(
            library
                .like("tl074")
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>(),
            ["A"]
        );
        for (text, why) in [
            (
                "*> trust: sure\n",
                "line 1: `sure` is not vendor, measured or generic",
            ),
            (
                "*> colour: red\n",
                "line 1: `colour` is not known of a model",
            ),
        ] {
            assert_eq!(Library::parse(text).unwrap_err(), why);
        }
    }

    #[test]
    fn a_subcircuit_is_given_its_nodes_in_its_own_order() {
        let ours = ["+", "-", "v+", "v-", "out"];
        let nodes = ["p", "m", "vcc", "vee", "o"].map(str::to_owned);
        let mut model = Library::parse(".subckt A out inn inp vn vp nc\n.ends\n")
            .unwrap()
            .get("A")
            .unwrap()
            .clone();
        assert_eq!(model.nodes(&ours, &nodes), nodes);
        let map = ["out", "-", "+", "v-", "v+", "0"].map(str::to_owned);
        assert_eq!(check_pins("opamp", 6, &map), Ok(()));
        model.pins = Some(map.to_vec());
        assert_eq!(
            model.nodes(&ours, &nodes),
            ["o", "m", "p", "vee", "vcc", "0"]
        );

        let map = |pins: &[&str]| pins.iter().map(|pin| (*pin).to_owned()).collect::<Vec<_>>();
        for (kind, has, pins, why) in [
            (
                "valve",
                3,
                vec!["p", "g", "k"],
                "valve is not a kind of component that has a model",
            ),
            (
                "triode",
                3,
                vec!["p", "g"],
                "the subcircuit has 3 pins and the map names 2",
            ),
            (
                "triode",
                3,
                vec!["a", "g", "k"],
                "`a` is not a pin of a triode (it has p, g, k); write `0` for a pin to hold at the \
                 ground",
            ),
            (
                "triode",
                3,
                vec!["p", "g", "0"],
                "the map leaves out the triode's pin `k`",
            ),
            (
                "triode",
                4,
                vec!["p", "g", "k", "k"],
                "the map names the triode's pin `k` twice",
            ),
        ] {
            assert_eq!(check_pins(kind, has, &map(&pins)), Err(why.to_owned()));
        }
        // Every kind that has pins here is a kind of component, with them.
        for kind in crate::circuit::KINDS {
            if let Some(pins) = pins_of(kind.name) {
                for pin in pins {
                    assert!(
                        kind.pins.contains(pin) || kind.optional_pins.contains(pin),
                        "{} has no pin {pin}",
                        kind.name
                    );
                }
            }
        }
    }

    #[test]
    fn models_are_added_to_a_library_once_each() {
        let more = Library::parse(".subckt MINE p g k\nD1 g k D_GRID\n.ends\n").unwrap();
        let all = Library::generic().with(more.models().cloned()).unwrap();
        // What it uses of the first library is found.
        assert_eq!(all.get("mine").unwrap().needs, ["D_GRID"]);
        assert!(all.get("QN_SMALL").unwrap().about.shipped);
        assert_eq!(
            all.with(more.models().cloned()).unwrap_err(),
            "the model MINE is there twice"
        );
    }

    #[test]
    fn what_is_not_a_library_is_refused_with_a_reason() {
        for (text, why) in [
            (".subckt A 1 2\nR1 1 2 1k\n", "the .subckt A has no .ends"),
            (".model", "line 1: a .model needs a name and a type"),
            (".model A D\n.model a D\n", "the model a is there twice"),
            (
                ".subckt A 1 2\n.subckt B 1 2\n.ends\n.ends\n",
                "line 2: a .subckt inside the .subckt A",
            ),
        ] {
            assert_eq!(Library::parse(text).unwrap_err(), why);
        }
        // Parameters are not pins.
        let library = Library::parse(".subckt T p g k mu=100\n.ends\n").unwrap();
        assert_eq!(
            library.get("T").unwrap().kind,
            ModelKind::Subcircuit(["p", "g", "k"].map(str::to_owned).to_vec())
        );
    }
}
