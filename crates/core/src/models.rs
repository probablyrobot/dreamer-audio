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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// As written in the library.
    pub name: String,
    pub kind: ModelKind,
    /// Its lines, as written, ending in a newline.
    pub text: String,
    /// The other models its text names, in capitals.
    pub needs: Vec<String>,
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
        GENERIC
            .get_or_init(|| Self::parse(include_str!("../models/generic.lib")).unwrap_or_default())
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
