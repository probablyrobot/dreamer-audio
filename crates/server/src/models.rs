//! The model library of a projects repository: the models that come with
//! the app and the ones brought in from outside, and bringing one in.
//!
//! A model that is brought in is run in a small circuit of its kind first,
//! so that one that does not load, or whose pins are in another order than
//! was said, is refused before any circuit uses it.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::ProjectPath;
use daudio_core::analysis::{Analysis, Kind};
use daudio_core::circuit::{Circuit, Unit, parse_quantity};
use daudio_core::models::{About, Library, Model, ModelKind, Trust, check_pins, kinds_of, pins_of};
use daudio_core::netlist::num;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::Database;
use crate::projects::Repository;
use crate::sim::analyses;
use crate::sim::report::{Report, eng};
use crate::sim::{RunError, Runner};

/// The models of a repository: the ones that come with the app, and the
/// ones in its database. A model that was brought in under a name the app
/// has since taken is left out, and said in the second part. So is one
/// whose name or text is not a model's: the database may have come from
/// someone else's repository, and what is in it is given to the
/// simulator, which does what a deck says.
pub fn library(database: &Database) -> Result<(Library, Vec<String>), String> {
    let mut library = Library::generic().clone();
    let mut notes = Vec::new();
    let (brought, unread) = database
        .models_read()
        .map_err(|error| format!("the models cannot be read from the database: {error}"))?;
    let mut left_out = |name: &str, problem: String| {
        notes.push(format!(
            "an imported model is left out: {}",
            match daudio_core::models::name_problem(name) {
                // Its name is not fit to be said either.
                Some(_) => problem,
                None => format!("{name}: {problem}"),
            }
        ));
    };
    for row in unread {
        left_out(&row.name, row.problem);
    }
    let mut sound = Vec::new();
    for model in brought {
        match model.problem() {
            None => sound.push(model),
            Some(problem) => left_out(&model.name, problem),
        }
    }
    // All at once, so that one finds the others it needs.
    let (own, taken): (Vec<Model>, Vec<Model>) = sound
        .into_iter()
        .partition(|model| library.get(&model.name).is_none());
    for model in taken {
        notes.push(format!(
            "the imported model {} is left out: the app has a model of that name now",
            model.name
        ));
    }
    library = library.with(own)?;
    // What the catalogue's parts state of their capacitors and
    // inductors goes with the models: a netlist is made from both.
    let parts = crate::parts::all(database).map_err(|error| error.to_string())?;
    Ok((library.with_parts(&parts), notes))
}

/// The same for a database nobody has open to write: it is only read, and
/// one that is not there yet gives the app's own models, with what the
/// seed's parts state: the catalogue it will be made with.
pub fn library_of(repository: &Repository) -> Result<Library, String> {
    let file = repository.database();
    if !file.exists() {
        return Ok(Library::generic()
            .clone()
            .with_parts(&daudio_core::parts::seed()));
    }
    let database = Database::open_read_only(&file)
        .map_err(|error| format!("the database cannot be read: {error}"))?;
    Ok(library(&database)?.0)
}

/// What [`library_of`] left out of a repository's models, a line for
/// each: a name the app has since taken, a row that is no model.
pub fn left_out_of(repository: &Repository) -> Result<Vec<String>, String> {
    let file = repository.database();
    if !file.exists() {
        return Ok(Vec::new());
    }
    let database = Database::open_read_only(&file)
        .map_err(|error| format!("the database cannot be read: {error}"))?;
    Ok(library(&database)?.1)
}

/// A model as it is listed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    pub name: String,
    /// The kinds of component it is for; none for one that only another
    /// model uses.
    #[serde(rename = "for")]
    pub kinds: Vec<String>,
    /// `NPN`, `D`, or `subcircuit`.
    pub spice: String,
    pub what: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub like: Vec<String>,
    pub trust: Trust,
    /// Whether it comes with the app.
    pub shipped: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub imported: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// `pspice` for one ngspice reads only with its PSpice behaviour set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dialect: String,
    /// A subcircuit's own pins, in its order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<String>,
    /// The component's pin on each of them, where the order is not ours.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub map: Vec<String>,
    /// The other models it uses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// Its SPICE text; only where one model is shown.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl Listed {
    pub fn of(model: &Model, with_text: bool) -> Self {
        let about = &model.about;
        let (spice, pins) = match &model.kind {
            ModelKind::Device(device) => (device.clone(), Vec::new()),
            ModelKind::Subcircuit(pins) => ("subcircuit".to_owned(), pins.clone()),
        };
        Self {
            name: model.name.clone(),
            kinds: about.kinds.clone(),
            spice,
            what: about.what.clone(),
            like: about.like.clone(),
            trust: about.trust,
            shipped: about.shipped,
            source: if about.shipped && about.source.is_empty() {
                "written for dreamer-audio".to_owned()
            } else {
                about.source.clone()
            },
            license: if about.shipped && about.license.is_empty() {
                "Apache-2.0".to_owned()
            } else {
                about.license.clone()
            },
            imported: about.imported.clone(),
            note: about.note.clone(),
            dialect: about.dialect.clone(),
            pins,
            map: model.pins.clone().unwrap_or_default(),
            needs: model.needs.clone(),
            text: if with_text {
                model.text.clone()
            } else {
                String::new()
            },
        }
    }

    /// One line of a list.
    pub fn line(&self) -> String {
        let mut line = format!("{} ({}", self.name, self.trust.name());
        if !self.shipped {
            line.push_str(", imported");
        }
        line.push(')');
        if !self.kinds.is_empty() {
            line.push_str(&format!(" for {}", self.kinds.join(", ")));
        }
        if !self.what.is_empty() {
            line.push_str(&format!(": {}", self.what));
        }
        if !self.like.is_empty() {
            line.push_str(&format!("; like {}", self.like.join(", ")));
        }
        line
    }

    /// Everything known of it.
    pub fn text(&self) -> String {
        let mut text = format!("{}\n", self.line());
        let mut say = |name: &str, value: &str| {
            if !value.is_empty() {
                text.push_str(&format!("{name}: {value}\n"));
            }
        };
        say("source", &self.source);
        say("license", &self.license);
        say("imported", &self.imported);
        say("note", &self.note);
        if self.dialect == daudio_core::models::PSPICE {
            say(
                "read as",
                &format!(
                    "PSpice (ngbehavior={}): so is the whole deck of every run that uses it",
                    daudio_core::models::PSPICE_BEHAVIOR
                ),
            );
        }
        say("its pins", &self.pins.join(" "));
        say("ours on them", &self.map.join(" "));
        say("uses", &self.needs.join(", "));
        if !self.text.is_empty() {
            text.push('\n');
            text.push_str(&self.text);
        }
        text
    }
}

/// The models of a library as they are listed: all, or those for one kind
/// of component.
pub fn listed(library: &Library, kind: Option<&str>) -> Vec<Listed> {
    library
        .models()
        .filter(|model| kind.is_none_or(|kind| model.about.kinds.iter().any(|k| k == kind)))
        .map(|model| Listed::of(model, false))
        .collect()
}

/// What to bring in.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Import {
    /// SPICE text: `.model` lines and `.subckt` blocks.
    pub text: String,
    /// Bring in only these of the text's models, and what they use.
    #[serde(default)]
    pub names: Vec<String>,
    /// The kind of component the text's subcircuits are models of.
    #[serde(default, rename = "for")]
    pub kind: Option<String>,
    /// The component's pin on each of a subcircuit's pins, in its order;
    /// `0` for one to hold at the ground.
    #[serde(default)]
    pub pins: Option<Vec<String>>,
    pub trust: Trust,
    #[serde(default)]
    pub what: String,
    #[serde(default)]
    pub like: Vec<String>,
    /// Where it came from.
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub note: String,
    /// Take the place of a model that was brought in before.
    #[serde(default)]
    pub replace: bool,
    /// The part it is a model of: its figures are measured and held
    /// against this record's (`crate::modelfigures`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<daudio_core::parts::Part>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImportError {
    /// The text, or what was said of it, cannot be taken.
    Refused(Vec<String>),
    /// A model did not do in its test circuit what its kind does.
    Failed(String),
    /// The test circuit could not be run at all.
    Sim(String),
    Io(String),
}

impl ImportError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Failed(_) => "failed_check",
            Self::Sim(_) => "sim",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(problems) => write!(f, "{}", problems.join("\n")),
            Self::Failed(why) | Self::Sim(why) | Self::Io(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for ImportError {}

fn refused(problem: impl Into<String>) -> ImportError {
    ImportError::Refused(vec![problem.into()])
}

/// What was brought in, and what each model did in its test circuit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Imported {
    pub models: Vec<Listed>,
    /// A sentence for each model that was run.
    pub checks: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// What each model was measured to do, beside the record of the
    /// part it was said to be a model of, as text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub figures: Vec<String>,
    /// The same, for a program: the model, and each of its figures.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compared: Vec<(String, Vec<daudio_core::modelfigures::Compared>)>,
}

impl Imported {
    pub fn text(&self) -> String {
        let mut text = String::new();
        for model in &self.models {
            text.push_str(&format!("imported {}\n", model.line()));
        }
        for check in &self.checks {
            text.push_str(&format!("checked: {check}\n"));
        }
        for note in &self.notes {
            text.push_str(&format!("note: {note}\n"));
        }
        for figures in &self.figures {
            text.push_str(figures);
        }
        if !self.compared.is_empty() {
            text.push_str(daudio_core::modelfigures::LIMITS);
            text.push('\n');
        }
        text
    }
}

/// The text for a JFET that was measured: its pinch-off voltage and its
/// saturation current, as read on the bench.
pub fn measured_jfet(
    name: &str,
    channel: &str,
    pinch_off: &str,
    saturation: &str,
    note: &str,
) -> Result<Import, ImportError> {
    let device = match channel {
        "n" => "NJF",
        "p" => "PJF",
        other => {
            return Err(refused(format!(
                "a JFET's channel is n or p, not `{other}`"
            )));
        }
    };
    let mut problems = Vec::new();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        problems.push(format!(
            "`{name}` cannot be a model's name: letters, digits and _ only"
        ));
    }
    let volts = parse_quantity(pinch_off, Unit::Volt).map(f64::abs);
    let amperes = parse_quantity(saturation, Unit::Ampere).map(f64::abs);
    match volts {
        Some(volts) if (0.05..=25.0).contains(&volts) => {}
        Some(_) => problems.push(format!(
            "a pinch-off voltage of {pinch_off} is out of a JFET's range (0.05 V to 25 V)"
        )),
        None => problems.push(format!("`{pinch_off}` is not a voltage, such as -1.2")),
    }
    match amperes {
        Some(amperes) if (1e-6..=1.0).contains(&amperes) => {}
        Some(_) => problems.push(format!(
            "a saturation current of {saturation} is out of a JFET's range (1 uA to 1 A)"
        )),
        None => problems.push(format!("`{saturation}` is not a current, such as 2.4m")),
    }
    let (Some(volts), Some(amperes), true) = (volts, amperes, problems.is_empty()) else {
        return Err(ImportError::Refused(problems));
    };
    // The saturation current is BETA * VTO^2, and a little more with the
    // voltage across it: it is taken as read with 9 V there.
    const LAMBDA: f64 = 0.005;
    let text = format!(
        ".model {name} {device}(VTO={} BETA={} LAMBDA={} RD=15 RS=15 CGS=5p CGD=3p IS=1p)\n",
        num(-volts),
        num(amperes / (volts * volts * (1.0 + LAMBDA * 9.0))),
        num(LAMBDA),
    );
    let said = format!(
        "pinch-off {}, saturation current {}",
        eng(-volts, "V"),
        eng(amperes, "A")
    );
    Ok(Import {
        text,
        kind: Some(format!("jfet_{channel}")),
        trust: Trust::Measured,
        what: format!(
            "{}-channel JFET as measured: {said}",
            channel.to_uppercase()
        ),
        source: "measured on the bench".to_owned(),
        note: if note.is_empty() {
            "only the pinch-off voltage and the saturation current are this part's; its \
             capacitances and the rest are typical"
                .to_owned()
        } else {
            note.to_owned()
        },
        replace: true,
        beside: None,
        ..Import::default()
    })
}

/// The models an import asks for, with what is known of each, before any
/// is run. `library` is what is there already.
pub fn chosen(library: &Library, import: &Import, today: &str) -> Result<Vec<Model>, ImportError> {
    let read = Library::parse(&import.text)
        .map_err(|problem| refused(format!("the text is not SPICE models: {problem}")))?;
    if read.models().next().is_none() {
        return Err(refused(
            "the text has no .model line and no .subckt block in it",
        ));
    }
    let mut problems = Vec::new();
    for name in &import.names {
        if read.get(name).is_none() {
            let there: Vec<&str> = read.names().collect();
            problems.push(format!(
                "the text has no model named {name}; it has {}",
                there.join(", ")
            ));
        }
    }
    if !problems.is_empty() {
        return Err(ImportError::Refused(problems));
    }
    let wanted: Vec<&Model> = if import.names.is_empty() {
        read.models().collect()
    } else {
        read.with_needs(import.names.iter().map(String::as_str))
    };
    // What another of them uses is brought in for that, and is not a
    // component's model itself.
    let used: Vec<&str> = wanted
        .iter()
        .flat_map(|model| model.needs.iter().map(String::as_str))
        .collect();
    let asked = |model: &Model| {
        import
            .names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&model.name))
    };
    if let Some(kind) = &import.kind
        && pins_of(kind).is_none()
    {
        problems.push(format!(
            "{kind} is not a kind of component that has a model"
        ));
        return Err(ImportError::Refused(problems));
    }

    let mut models = Vec::new();
    for model in wanted {
        let mut model = model.clone();
        match library.get(&model.name) {
            Some(had) if had.about.shipped => problems.push(format!(
                "{} is the name of a model that comes with the app; one of your own needs \
                 another name",
                model.name
            )),
            Some(_) if !import.replace => problems.push(format!(
                "a model named {} was imported before; say to replace it, or remove it first",
                model.name
            )),
            _ => {}
        }
        let inner = used.contains(&model.name.to_ascii_uppercase().as_str()) && !asked(&model);
        let mut about = About {
            trust: import.trust,
            source: import.source.clone(),
            license: import.license.clone(),
            imported: today.to_owned(),
            ..About::default()
        };
        match &model.kind {
            ModelKind::Device(device) => {
                let kinds = kinds_of(device);
                about.kinds = match &import.kind {
                    Some(kind) if kinds.contains(&kind.as_str()) => vec![kind.clone()],
                    Some(kind) if !inner && !kinds.is_empty() => {
                        problems.push(format!(
                            "{} is a .model of type {device}, which is for {} and not for {kind}",
                            model.name,
                            kinds.join(", ")
                        ));
                        Vec::new()
                    }
                    _ => kinds.iter().map(|kind| (*kind).to_owned()).collect(),
                };
            }
            ModelKind::Subcircuit(has) if !inner => {
                let Some(kind) = &import.kind else {
                    problems.push(format!(
                        "{} is a subcircuit with the pins {}: say what kind of component it is \
                         a model of (opamp, triode, npn, ...)",
                        model.name,
                        has.join(" ")
                    ));
                    continue;
                };
                let ours = pins_of(kind).unwrap_or_default();
                match &import.pins {
                    Some(map) => match check_pins(kind, has.len(), map) {
                        Ok(()) => {
                            // Written only where the order is not ours.
                            if map.iter().map(String::as_str).ne(ours.iter().copied()) {
                                model.pins = Some(map.clone());
                            }
                        }
                        Err(problem) => problems.push(format!("{}: {problem}", model.name)),
                    },
                    None if has.len() != ours.len() => problems.push(format!(
                        "{} has the pins {} and a {kind} has {}: say which of the {kind}'s \
                         pins goes on each of the model's, in the model's order, with 0 for \
                         one to hold at the ground",
                        model.name,
                        has.join(" "),
                        ours.join(" ")
                    )),
                    None => {}
                }
                about.kinds = vec![kind.clone()];
            }
            ModelKind::Subcircuit(_) => {}
        }
        if !inner {
            about.what.clone_from(&import.what);
            about.like.clone_from(&import.like);
            about.note.clone_from(&import.note);
        }
        model.about = about;
        models.push(model);
    }
    if !problems.is_empty() {
        return Err(ImportError::Refused(problems));
    }
    Ok(models)
}

/// Reads a test circuit: given the voltage on each net and the bench's
/// sign, what the model did, or why that is not what its kind does.
type Judge = fn(&dyn Fn(&str) -> f64, f64) -> Result<String, String>;

/// A test circuit and how to read it.
struct Bench {
    circuit: Value,
    /// From the voltage on each net: what the model did, or why that is
    /// not what its kind does.
    judge: Judge,
    /// `1` or `-1`: the P kinds are run upside down.
    sign: f64,
}

pub(crate) fn part(reference: &str, kind: &str, value: &str, pins: &[(&str, &str)]) -> Value {
    let pins: serde_json::Map<String, Value> = pins
        .iter()
        .map(|(pin, net)| ((*pin).to_owned(), json!(net)))
        .collect();
    json!({ "ref": reference, "kind": kind, "value": value, "pins": pins })
}

pub(crate) fn device(reference: &str, kind: &str, model: &str, pins: &[(&str, &str)]) -> Value {
    let pins: serde_json::Map<String, Value> = pins
        .iter()
        .map(|(pin, net)| ((*pin).to_owned(), json!(net)))
        .collect();
    json!({ "ref": reference, "kind": kind, "model": model, "pins": pins })
}

pub(crate) fn supply(name: &str, net: &str, volts: f64) -> Value {
    json!({ "name": name, "kind": "supply", "net": net, "voltage": format!("{volts}") })
}

pub(crate) fn circuit(components: Vec<Value>, ports: Vec<Value>) -> Value {
    json!({
        "format": 1,
        "name": "Model check",
        "components": components,
        "nets": [{ "name": "gnd", "class": "ground" }],
        "ports": ports,
    })
}

/// Whether the live engine plays a tube's model: a stage of one tube
/// with it is compiled as any circuit is, and what the engine refuses
/// is the answer.
pub fn plays_live(library: &Library, model: &str, kind: &str) -> Result<(), Vec<String>> {
    let mut pins = vec![("p", "p"), ("k", "k")];
    if kind == "pentode" {
        pins.extend([("g2", "vcc"), ("g1", "in")]);
    } else {
        pins.push(("g", "in"));
    }
    let load = if kind == "pentode" { "2k" } else { "100k" };
    let stage = circuit(
        vec![
            part("R1", "resistor", load, &[("1", "vcc"), ("2", "p")]),
            part("R2", "resistor", "1k", &[("1", "k"), ("2", "gnd")]),
            device("X1", kind, model, &pins),
        ],
        vec![
            supply("B+", "vcc", 250.0),
            json!({ "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } }),
            json!({ "name": "out", "kind": "output", "net": "p",
                    "load": { "kind": "resistive", "resistance": "1M" } }),
        ],
    );
    let stage = Circuit::from_json(&stage.to_string()).map_err(|error| vec![error.to_string()])?;
    crate::live::compile(&stage, library, 48_000.0, None, None).map(|_| ())
}

/// The test circuit of a kind of component, with `model` in it.
fn bench(kind: &str, model: &str) -> Option<Bench> {
    let sign = if matches!(kind, "pnp" | "jfet_p" | "mosfet_p") {
        -1.0
    } else {
        1.0
    };
    let resistor = |reference: &str, value: &str, a: &str, b: &str| {
        part(reference, "resistor", value, &[("1", a), ("2", b)])
    };
    Some(match kind {
        // Forwards from 9 V through 1k, and backwards from 100 V through
        // 100k.
        "diode" | "led" | "zener" => Bench {
            circuit: circuit(
                vec![
                    resistor("R1", "1k", "vcc", "a"),
                    device("D1", kind, model, &[("a", "a"), ("k", "gnd")]),
                    resistor("R2", "100k", "high", "k"),
                    device("D2", kind, model, &[("a", "gnd"), ("k", "k")]),
                ],
                vec![supply("9V", "vcc", 9.0), supply("100V", "high", 100.0)],
            ),
            judge: |v, _| {
                let forward = v("a");
                let current = (9.0 - forward) / 1e3;
                if !(0.0..=6.0).contains(&forward) {
                    return Err(format!(
                        "it does not conduct forwards: {} stays across it from 9 V through 1k",
                        eng(forward, "V")
                    ));
                }
                let back = v("k");
                let backwards = if back < 0.5 {
                    return Err(format!(
                        "it conducts backwards as it does forwards ({} across it)",
                        eng(back, "V")
                    ));
                } else if back < 95.0 {
                    format!("breaks down at {} the other way", eng(back, "V"))
                } else {
                    "blocks 100 V the other way".to_owned()
                };
                Ok(format!(
                    "{} across it at {}; {backwards}",
                    eng(forward, "V"),
                    eng(current, "A")
                ))
            },
            sign,
        },
        // Base current through 1M, collector through 100 ohms.
        "npn" | "pnp" => Bench {
            circuit: circuit(
                vec![
                    resistor("R1", "1M", "vcc", "b"),
                    resistor("R2", "100", "vcc", "c"),
                    resistor("R3", "10M", "c", "gnd"),
                    device("Q1", kind, model, &[("c", "c"), ("b", "b"), ("e", "gnd")]),
                ],
                vec![supply("9V", "vcc", 9.0 * sign)],
            ),
            judge: |v, sign| {
                let (base, collector) = (v("b") * sign, v("c") * sign);
                let into_base = (9.0 - base) / 1e6;
                let into_collector = (9.0 - collector) / 100.0;
                if !(0.05..=1.5).contains(&base) {
                    return Err(format!(
                        "its base sits at {} from its emitter, which is not a junction's drop",
                        eng(base, "V")
                    ));
                }
                let gain = into_collector / into_base;
                if gain < 2.0 {
                    return Err(format!(
                        "its collector carries {} for {} into its base: no gain",
                        eng(into_collector, "A"),
                        eng(into_base, "A")
                    ));
                }
                Ok(format!(
                    "a current gain of {gain:.0} at {}, with {} from base to emitter",
                    eng(into_collector, "A"),
                    eng(base, "V")
                ))
            },
            sign,
        },
        // On 9 V: one with its gate at its source, for the saturation current; one
        // with 10M under its source, which settles next to pinch-off.
        "jfet_n" | "jfet_p" => Bench {
            circuit: circuit(
                vec![
                    resistor("R1", "10", "vcc", "d"),
                    device("J1", kind, model, &[("d", "d"), ("g", "gnd"), ("s", "gnd")]),
                    resistor("R2", "10M", "s", "gnd"),
                    device("J2", kind, model, &[("d", "vcc"), ("g", "gnd"), ("s", "s")]),
                ],
                vec![supply("9V", "vcc", 9.0 * sign)],
            ),
            judge: |v, sign| {
                let saturation = (9.0 - v("d") * sign) / 10.0;
                let pinch = v("s") * sign;
                if saturation < 1e-6 {
                    return Err(format!(
                        "it carries {} with its gate at its source: it does not conduct",
                        eng(saturation, "A")
                    ));
                }
                if !(0.02..8.7).contains(&pinch) {
                    return Err(format!(
                        "its source settles at {} over 10M, so its gate does not pinch it off",
                        eng(pinch, "V")
                    ));
                }
                Ok(format!(
                    "a saturation current of {} and a pinch-off near {}",
                    eng(saturation, "A"),
                    eng(-pinch, "V")
                ))
            },
            sign,
        },
        // One with its gate on its drain, one with its gate at its source.
        "mosfet_n" | "mosfet_p" => Bench {
            circuit: circuit(
                vec![
                    resistor("R1", "10k", "vcc", "d"),
                    device("M1", kind, model, &[("d", "d"), ("g", "d"), ("s", "gnd")]),
                    resistor("R2", "10k", "vcc", "off"),
                    device(
                        "M2",
                        kind,
                        model,
                        &[("d", "off"), ("g", "gnd"), ("s", "gnd")],
                    ),
                ],
                vec![supply("15V", "vcc", 15.0 * sign)],
            ),
            judge: |v, sign| {
                let (on, off) = (v("d") * sign, v("off") * sign);
                if !(0.05..14.5).contains(&on) {
                    return Err(format!(
                        "with its gate on its drain it settles at {}: it does not turn on as \
                         a MOSFET does",
                        eng(on, "V")
                    ));
                }
                let rest = if off > 14.0 {
                    "off with its gate at its source".to_owned()
                } else {
                    format!(
                        "carries {} with its gate at its source",
                        eng((15.0 - off) / 1e4, "A")
                    )
                };
                Ok(format!(
                    "carries {} with {} from gate to source; {rest}",
                    eng((15.0 - on) / 1e4, "A"),
                    eng(on * sign, "V")
                ))
            },
            sign,
        },
        // A follower on +-15 V, with 1 V on its input.
        "opamp" => Bench {
            circuit: circuit(
                vec![
                    resistor("R1", "14k", "vp", "ref"),
                    resistor("R2", "1k", "ref", "gnd"),
                    resistor("R3", "10k", "out", "gnd"),
                    device(
                        "U1",
                        kind,
                        model,
                        &[
                            ("+", "ref"),
                            ("-", "out"),
                            ("v+", "vp"),
                            ("v-", "vn"),
                            ("out", "out"),
                        ],
                    ),
                ],
                vec![supply("V+", "vp", 15.0), supply("V-", "vn", -15.0)],
            ),
            judge: |v, _| {
                let (asked, out) = (v("ref"), v("out"));
                if !(0.8..=1.2).contains(&asked) {
                    return Err(format!(
                        "its input pulls the 1 V it is given to {}. If the model is sound, \
                         its pins are in another order than was said",
                        eng(asked, "V")
                    ));
                }
                if (out - asked).abs() > 0.05 {
                    return Err(format!(
                        "as a follower it gives {} for {} in: it does not follow. If the \
                         model is sound, its pins are in another order than was said",
                        eng(out, "V"),
                        eng(asked, "V")
                    ));
                }
                Ok(format!(
                    "as a follower on +-15 V it gives {} for {} in",
                    eng(out, "V"),
                    eng(asked, "V")
                ))
            },
            sign,
        },
        // 250 V through 100k, 1.5k under the cathode.
        "triode" => Bench {
            circuit: circuit(
                vec![
                    resistor("R1", "100k", "b", "p"),
                    resistor("R2", "1M", "g", "gnd"),
                    resistor("R3", "1.5k", "k", "gnd"),
                    device("V1", kind, model, &[("p", "p"), ("g", "g"), ("k", "k")]),
                ],
                vec![supply("B+", "b", 250.0)],
            ),
            judge: |v, _| {
                let (plate, cathode) = (v("p"), v("k"));
                let current = (250.0 - plate) / 1e5;
                if !(5.0..=245.0).contains(&plate) || cathode <= 0.0 {
                    return Err(format!(
                        "from 250 V through 100k its plate rests at {} and its cathode at {}: \
                         it is not biased as a triode is. If the model is sound, its pins are \
                         in another order than was said",
                        eng(plate, "V"),
                        eng(cathode, "V")
                    ));
                }
                Ok(format!(
                    "from 250 V through 100k, with 1.5k under its cathode, its plate rests \
                     at {} and carries {}; the cathode is at {}",
                    eng(plate, "V"),
                    eng(current, "A"),
                    eng(cathode, "V")
                ))
            },
            sign,
        },
        // 250 V on plate and screen through 1k each, 250 ohms under the
        // cathode.
        "pentode" => Bench {
            circuit: circuit(
                vec![
                    resistor("R1", "1k", "b", "p"),
                    resistor("R2", "1k", "b", "g2"),
                    resistor("R3", "100k", "g1", "gnd"),
                    resistor("R4", "250", "k", "gnd"),
                    device(
                        "V1",
                        kind,
                        model,
                        &[("p", "p"), ("g2", "g2"), ("g1", "g1"), ("k", "k")],
                    ),
                ],
                vec![supply("B+", "b", 250.0)],
            ),
            judge: |v, _| {
                let plate = (250.0 - v("p")) / 1e3;
                let screen = (250.0 - v("g2")) / 1e3;
                let cathode = v("k");
                if !(1e-4..=0.24).contains(&plate) || screen < 0.0 || screen > plate {
                    return Err(format!(
                        "on 250 V with 250 ohms under its cathode its plate carries {} and \
                         its screen {}: it is not biased as a pentode is. If the model is \
                         sound, its pins are in another order than was said",
                        eng(plate, "A"),
                        eng(screen, "A")
                    ));
                }
                Ok(format!(
                    "on 250 V with 250 ohms under its cathode its plate carries {} and its \
                     screen {}; the cathode is at {}",
                    eng(plate, "A"),
                    eng(screen, "A"),
                    eng(cathode, "V")
                ))
            },
            sign,
        },
        // Both plates on 300 V, 2k from the cathode to the ground.
        "rectifier_tube" => Bench {
            circuit: circuit(
                vec![
                    resistor("R1", "2k", "k", "gnd"),
                    resistor("R2", "10M", "b", "gnd"),
                    device("V1", kind, model, &[("p1", "b"), ("p2", "b"), ("k", "k")]),
                ],
                vec![supply("B+", "b", 300.0)],
            ),
            judge: |v, _| {
                let out = v("k");
                if !(150.0..300.0).contains(&out) {
                    return Err(format!(
                        "with 300 V on its plates and 2k from its cathode it gives {}: it \
                         does not conduct as a rectifier does",
                        eng(out, "V")
                    ));
                }
                Ok(format!(
                    "it drops {} at {}",
                    eng(300.0 - out, "V"),
                    eng(out / 2e3, "A")
                ))
            },
            sign,
        },
        _ => return None,
    })
}

pub(crate) fn operating_point(report: &Report) -> impl Fn(&str) -> f64 + '_ {
    |net: &str| {
        if net == "gnd" {
            return 0.0;
        }
        report
            .table("nets")
            .and_then(|table| table.value(net, "voltage"))
            .unwrap_or(f64::NAN)
    }
}

/// Runs a model in the test circuit of a kind and says what it did.
/// `library` has the model in it.
pub async fn check(
    runner: &Runner,
    library: &Library,
    model: &str,
    kind: &str,
) -> Result<String, ImportError> {
    let Some(bench) = bench(kind, model) else {
        return Err(refused(format!(
            "{kind} is not a kind of component that has a model"
        )));
    };
    let circuit = Circuit::from_json(&bench.circuit.to_string())
        .map_err(|error| ImportError::Io(format!("the test circuit of a {kind}: {error}")))?;
    let analysis = Analysis::new("model-check", Kind::Op);
    let report = analyses::run_on(
        runner,
        library,
        &crate::sounds::Library::starter_only(),
        circuit,
        Path::new(""),
        &ProjectPath::root(),
        &analysis,
    )
    .await
    .map_err(|error| match error {
        RunError::Circuit(problems) => ImportError::Failed(format!(
            "{model} cannot be put in the test circuit of a {kind}: {}",
            problems.join("; ")
        )),
        RunError::Sim(error) => ImportError::Failed(format!(
            "{model} did not run in the test circuit of a {kind}: {error}"
        )),
        other => ImportError::Sim(other.to_string()),
    })?;
    let volts = operating_point(&report);
    match (bench.judge)(&volts, bench.sign) {
        Ok(did) => Ok(format!("{model} as {kind}: {did}")),
        Err(why) => Err(ImportError::Failed(format!(
            "{model} does not do what a {kind} does in its test circuit: {why}"
        ))),
    }
}

/// Reads an import, runs each model that is for a kind of component in
/// that kind's test circuit, and gives the models to write. Nothing is
/// written here.
pub async fn prepare(
    runner: &Runner,
    library: &Library,
    import: &Import,
    today: &str,
) -> Result<(Vec<Model>, Imported), ImportError> {
    // A record's name goes into the model's note: one that is not a
    // part's record is not taken from whoever asked.
    if let Some(part) = &import.beside {
        let problems = part.problems();
        if !problems.is_empty() {
            return Err(ImportError::Refused(problems));
        }
    }
    let mut models = chosen(library, import, today)?;
    // The library as it will be: what is replaced is taken out first.
    let kept = library
        .models()
        .filter(|had| {
            !models
                .iter()
                .any(|model| model.name.eq_ignore_ascii_case(&had.name))
        })
        .cloned();
    let mut with = Library::default()
        .with(kept.chain(models.iter().cloned()))
        .map_err(refused)?;
    let mut imported = Imported {
        models: Vec::new(),
        checks: Vec::new(),
        notes: Vec::new(),
        figures: Vec::new(),
        compared: Vec::new(),
    };
    for model in &mut models {
        // One run says what a .model of a diode is, whichever it is used as.
        if let Some(kind) = model.about.kinds.first().cloned() {
            let checked = match check(runner, &with, &model.name, &kind).await {
                // A subcircuit ngspice will not run as it reads one may
                // be written for PSpice: it is tried once more with
                // ngspice's PSpice behaviour set, and kept as such if
                // it then does what its kind does.
                Err(ImportError::Failed(native))
                    if matches!(model.kind, ModelKind::Subcircuit(_))
                        && native.contains(" did not run in the test circuit of ") =>
                {
                    if let Some(problem) = daudio_core::models::pspice_problem(&model.text) {
                        return Err(ImportError::Failed(format!(
                            "{native}. It was not tried as PSpice: {problem}"
                        )));
                    }
                    let mut other = model.clone();
                    other.about.dialect = daudio_core::models::PSPICE.to_owned();
                    let others = with
                        .models()
                        .filter(|had| !had.name.eq_ignore_ascii_case(&other.name))
                        .cloned()
                        .collect::<Vec<_>>();
                    let as_pspice = Library::default()
                        .with(others.into_iter().chain([other]))
                        .map_err(refused)?
                        .with_parts_of(&with);
                    match check(runner, &as_pspice, &model.name, &kind).await {
                        Ok(did) => {
                            model.about.dialect = daudio_core::models::PSPICE.to_owned();
                            with = as_pspice;
                            imported.notes.push(format!(
                                "{} is read as PSpice: ngspice would not run it as it reads a \
                                 model itself, and does with its PSpice behaviour set \
                                 (ngbehavior={}). Every run of a circuit that uses it is read \
                                 that way, the whole deck",
                                model.name,
                                daudio_core::models::PSPICE_BEHAVIOR
                            ));
                            did
                        }
                        // Not that either: what it said the first time.
                        Err(_) => return Err(ImportError::Failed(native)),
                    }
                }
                other => other?,
            };
            imported.checks.push(checked);
            // Whether it can be heard as a knob is turned is said when
            // it is brought in, not found out at the first note.
            if matches!(kind.as_str(), "triode" | "pentode") {
                imported
                    .notes
                    .push(match plays_live(&with, &model.name, &kind) {
                        Ok(()) => format!(
                            "{} is played live as it is written: the live engine plays every \
                         source of it, so what it says of its grid's current, and of its \
                         screen's, is heard as ngspice runs it",
                            model.name
                        ),
                        Err(why) => format!(
                            "{} is not played live: {}. ngspice runs it, so every analysis and \
                         every render of a circuit with it is the model's; live play of such \
                         a circuit is refused, and is not made to work with another model in \
                         its place",
                            model.name,
                            why.join("; ")
                        ),
                    });
            }
            // A model that does what its kind does is kept whatever its
            // figures are: they are said, and the reader judges.
            if let Some(part) = &import.beside {
                match crate::modelfigures::measured_beside(runner, &with, &model.name, &kind, part)
                    .await
                {
                    Ok(figures) => {
                        let compared = daudio_core::modelfigures::compared(&figures, part);
                        imported.figures.push(daudio_core::modelfigures::text(
                            &model.name,
                            part,
                            &compared,
                        ));
                        let summary = daudio_core::modelfigures::summary(part, &compared, today);
                        model.about.note = if model.about.note.is_empty() {
                            summary
                        } else {
                            format!("{} {summary}", model.about.note)
                        };
                        imported.compared.push((model.name.clone(), compared));
                    }
                    Err(problem) => imported.notes.push(format!(
                        "its figures were not held against the record of {}: {problem}",
                        part.id
                    )),
                }
            }
        }
        let listed = Listed::of(with.get(&model.name).unwrap_or(model), false);
        imported.models.push(Listed {
            note: model.about.note.clone(),
            ..listed
        });
    }
    if import.source.is_empty() {
        imported
            .notes
            .push("no source was given: say where it came from, to find it again".to_owned());
    }
    if import.license.is_empty() && import.trust == Trust::Vendor {
        imported.notes.push(
            "no license was given: a vendor's model stays in the projects repository, and \
             whether that may be shared is for you to find out"
                .to_owned(),
        );
    }
    Ok((models, imported))
}

/// A model as text that can be brought in again: what is known of it in
/// comments, then its lines.
pub fn kept_text(model: &Model) -> String {
    let about = &model.about;
    // A name is whatever the database held: on one line, whatever it is.
    let name = model.name.replace(|c: char| c.is_control(), " ");
    let mut text = format!("* {name}, as it was in the model library\n");
    let mut say = |name: &str, value: &str| {
        if !value.is_empty() {
            text.push_str(&format!("* {name}: {value}\n"));
        }
    };
    say("for", &about.kinds.join(" "));
    say("pins", &model.pins.as_deref().unwrap_or_default().join(" "));
    say("trust", about.trust.name());
    say("what", &about.what);
    say("like", &about.like.join(" "));
    say("source", &about.source);
    say("license", &about.license);
    say("imported", &about.imported);
    say("note", &about.note);
    say("dialect", &about.dialect);
    text.push_str(&model.text);
    text
}

/// Where something taken out of the database is kept: a file in this
/// directory of the trash, which is made, named for the thing. A name is
/// whatever the database held, so only what a file's name can safely be
/// is kept of it, and the file is in that directory or is not written.
pub(crate) fn trash_file(
    trash: &Path,
    name: &str,
    what: &str,
    extension: &str,
) -> Result<PathBuf, String> {
    fs::create_dir_all(trash).map_err(|error| error.to_string())?;
    let mut stem: String = name
        .chars()
        .map(|c| match c {
            c if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+') => c,
            '.' => '.',
            _ => '_',
        })
        .take(64)
        .collect();
    if stem.is_empty() || stem.starts_with('.') {
        stem.insert_str(0, what);
    }
    let inside = |file: &Path| {
        file.parent() == Some(trash)
            && file.file_name().is_some_and(|name| {
                Path::new(name).components().count() == 1 && name != ".." && name != "."
            })
    };
    let mut file = trash.join(format!("{stem}.{extension}"));
    let mut count = 1;
    // Taken is whatever has the name, a link that leads nowhere too:
    // writing to that would make a file wherever it points.
    while file.symlink_metadata().is_ok() {
        count += 1;
        file = trash.join(format!("{stem}-{count}.{extension}"));
    }
    if !inside(&file) {
        return Err(format!(
            "{} would not be in the trash; nothing was removed",
            file.display()
        ));
    }
    Ok(file)
}

/// Takes an imported model out of the library. Its text goes to the
/// repository's trash first.
pub fn remove(
    database: &mut Database,
    repository: &Repository,
    name: &str,
) -> Result<Listed, ImportError> {
    if Library::generic().get(name).is_some() {
        return Err(refused(format!(
            "{name} comes with the app and cannot be removed"
        )));
    }
    let io = |error: &dyn fmt::Display| ImportError::Io(error.to_string());
    let (models, unread) = database.models_read().map_err(|error| io(&error))?;
    // A row that is not a model can be taken out too: as a model in
    // name only, with its text kept as comments, so that what goes to
    // the trash can do nothing wherever it is read.
    let not_one = unread
        .iter()
        .find(|row| row.name.eq_ignore_ascii_case(name))
        .map(|row| {
            let text: String = row
                .text
                .lines()
                .map(|line| format!("* {}\n", line.replace(|c: char| c.is_control(), " ")))
                .collect();
            Model {
                name: row.name.clone(),
                kind: ModelKind::Device(String::new()),
                text: format!("* not a model: {}\n{text}", row.problem),
                needs: Vec::new(),
                pins: None,
                about: daudio_core::models::About::default(),
            }
        });
    let Some(model) = models
        .iter()
        .find(|model| model.name.eq_ignore_ascii_case(name))
        .or(not_one.as_ref())
    else {
        return Err(refused(format!("there is no imported model named {name}")));
    };
    let file = trash_file(
        &repository.trash_dir().join("models"),
        &model.name,
        "model",
        "lib",
    )
    .map_err(|problem| io(&problem))?;
    fs::write(&file, kept_text(model)).map_err(|error| io(&error))?;
    database
        .remove_model(&model.name)
        .map_err(|error| io(&error))?;
    Ok(Listed::of(model, false))
}

#[cfg(all(test, unix))]
mod tests {
    use super::trash_file;

    #[test]
    fn a_name_in_the_trash_is_never_a_links() {
        let trash = tempfile::TempDir::new().unwrap();
        let outside = tempfile::TempDir::new().unwrap();
        // A link that leads nowhere has the first name: writing to it
        // would make the file it points at.
        std::os::unix::fs::symlink(
            outside.path().join("made.json"),
            trash.path().join("amp.json"),
        )
        .unwrap();
        let file = trash_file(trash.path(), "amp", "model", "json").unwrap();
        assert_eq!(file, trash.path().join("amp-2.json"));
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}
