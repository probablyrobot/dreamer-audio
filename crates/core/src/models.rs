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
    /// How its text is to be read: nothing for ngspice's own reading,
    /// [`PSPICE`] for one ngspice takes only with its PSpice behaviour
    /// set. Found by running it when it is brought in, not said by it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dialect: String,
}

/// The dialect of a model that ngspice reads only with `ngbehavior=psa`.
pub const PSPICE: &str = "pspice";

/// What ngspice is told, before it reads a deck that has such a model.
pub const PSPICE_BEHAVIOR: &str = "psa";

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
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Library {
    models: BTreeMap<String, Model>,
    /// What the catalogue's parts state of a capacitor or an inductor
    /// besides its value, by the part's key: a netlist is made from a
    /// circuit and this library, and writes it for a component whose
    /// part is one of these.
    passives: BTreeMap<String, crate::parts::Passive>,
    /// What they state of how a potentiometer is made, the same way.
    tracks: BTreeMap<String, crate::parts::Track>,
    /// What they state of a transformer's windings.
    wound: BTreeMap<String, crate::parts::Wound>,
    /// What they state of a loudspeaker.
    drivers: BTreeMap<String, crate::parts::Driver>,
    /// What they state of a transistor's gain, or of a JFET's current
    /// and cut-off voltage.
    ranges: BTreeMap<String, crate::parts::Ranges>,
    /// The parts the catalogue has, by key: a part that states no such
    /// figure is told from one there is no record of.
    known: BTreeSet<String>,
    /// Whose each part's figures are, where its record says.
    from: BTreeMap<String, BTreeMap<String, crate::parts::FigureFrom>>,
    /// What each op-amp of the catalogue states of itself, by the names
    /// a record of live figures has for them ([`crate::reduced`]).
    opamps: BTreeMap<String, BTreeMap<&'static str, f64>>,
    /// The op-amps whose record says which way their input current
    /// flows, and whether that is out of the inputs.
    input_out: BTreeMap<String, bool>,
}

/// The words of a line: letters, digits and `_`, in capitals.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_uppercase)
}

/// The longest name a model may have.
const LONGEST_NAME: usize = 64;

/// What is wrong with a name for a model, if anything. A name goes into
/// netlists and into the names of files, so it is only what a SPICE name
/// needs: letters, digits, `_`, `-`, `.` and `+`, beginning with a
/// letter, a digit or `_`.
pub fn name_problem(name: &str) -> Option<String> {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+');
    let begins = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    if name.len() > LONGEST_NAME {
        Some(format!(
            "a model's name is at most {LONGEST_NAME} characters, and this one has {}",
            name.len()
        ))
    } else if !begins || !name.chars().all(fits) {
        // Said without what cannot be shown: the name may hold anything.
        let shown: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        Some(format!(
            "`{shown}` is not a name for a model: use letters, digits, `_`, `-`, `.` and `+`, \
             beginning with a letter or a digit"
        ))
    } else {
        None
    }
}

/// The dot commands that describe a device, and so may be in a model's
/// text.
const DESCRIBING: [&str; 6] = [".model", ".subckt", ".ends", ".param", ".params", ".func"];

/// The kinds of `.model` a device's description has: the simulator's own
/// devices. Its other kinds are code models, and some of those read a
/// file or start a program.
const KINDS: [&str; 21] = [
    "d", "npn", "pnp", "njf", "pjf", "nmos", "pmos", "vdmos", "nmf", "pmf", "nhfet", "phfet", "sw",
    "csw", "r", "c", "l", "ltra", "urc", "txl", "cpl",
];

/// Code models that read a file or start a program, wherever in a line
/// they are named: a `.model` may name its kind on a line of its own.
const REACHING_OUT: [&str; 6] = [
    "filesource",
    "d_source",
    "d_state",
    "d_process",
    "d_cosim",
    "file",
];

/// What in a line goes beyond describing a device, if anything: an
/// element that is a code model, a `.model` of a kind that is not one of
/// the simulator's own devices, or the name of something that reads a
/// file or starts a program.
fn beyond_a_device(trimmed: &str) -> Option<String> {
    let lower = trimmed.to_ascii_lowercase();
    let mut words = lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .filter(|word| !word.is_empty());
    if let Some(named) = words.clone().find(|word| REACHING_OUT.contains(word)) {
        return Some(format!(
            "it names `{named}`, which is how a model reads a file or starts a program; a \
             model here does neither"
        ));
    }
    let first = words.next().unwrap_or_default();
    if trimmed.starts_with(['a', 'A']) {
        return Some(
            "it begins with `a`, an element made of code and not of a device; a model here \
             holds none"
                .to_owned(),
        );
    }
    if first == ".model" {
        // The name, then the kind, told as the simulator tells them:
        // by spaces, brackets, commas and equals signs. A kind that is
        // not on the line cannot be held to the list, so it has to be.
        let kind = lower
            .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | '='))
            .filter(|word| !word.is_empty())
            .nth(2);
        return match kind {
            Some(kind) if KINDS.contains(&kind) => None,
            Some(kind) => Some(format!(
                "`{kind}` is not a kind of device a model is taken for ({})",
                KINDS.join(", ")
            )),
            None => Some("a `.model` states its kind on its own line, after its name".to_owned()),
        };
    }
    None
}

/// The ways a line may be read once a comment at its end is left out:
/// whole, and cut before each `;`, `//` and `$` in it. Which of them
/// begins a comment depends on what stands about it and on the dialect
/// the simulator reads in, so none is taken for the one: a model is
/// held to describing a device under every one of them.
fn readings(line: &str) -> Vec<&str> {
    let mut all = vec![line];
    for (at, c) in line.char_indices() {
        let rest = &line[at + c.len_utf8()..];
        if c == ';' || c == '$' || (c == '/' && rest.starts_with('/')) {
            all.push(line[..at].trim_end());
        }
    }
    all
}

/// The most ways one joined line is read in before a model is refused
/// for having too many.
const MOST_READINGS: usize = 512;

/// What a model's text holds that goes beyond a device once its lines
/// are joined as the simulator joins them, if anything. A line that
/// begins with `+` is more of the one before, with nothing put between
/// and the comment at the first one's end left out, so a word may be
/// made of the end of one line and the start of the next, and a
/// `.model`'s kind may be finished on the line after it.
fn joined_problem(text: &str) -> Option<String> {
    // The ways the line being joined reads so far.
    let mut whole: Vec<String> = Vec::new();
    let ask = |whole: &[String]| whole.iter().find_map(|one| beyond_a_device(one));
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('*') {
            continue;
        }
        match trimmed.strip_prefix('+') {
            Some(more) => {
                let more = readings(more);
                if whole.len() * more.len() > MOST_READINGS {
                    return Some(
                        "a line of it goes on over too many lines with `;`, `$` or `//` in \
                         them to be read in every way the simulator may read it"
                            .to_owned(),
                    );
                }
                whole = whole
                    .iter()
                    .flat_map(|so_far| more.iter().map(move |more| format!("{so_far}{more}")))
                    .collect();
            }
            None => {
                if let Some(problem) = ask(&whole) {
                    return Some(problem);
                }
                whole = readings(trimmed).into_iter().map(str::to_owned).collect();
            }
        }
    }
    ask(&whole)
}

/// What is wrong with a line of a model's text, if anything. The text is
/// given to the simulator as it is, and the simulator does what a deck
/// says: a `.control` block runs commands, and `.include` and `.lib`
/// read files. So a line is a comment, more of the line before, an
/// element, or one of the few dot commands that describe a device, and
/// it names no file.
pub fn line_problem(line: &str) -> Option<String> {
    let trimmed = line.trim();
    // A comment is shown as it is where a model is shown, so it too is
    // text and nothing that moves a terminal's cursor or colours it.
    if trimmed.chars().any(|c| c.is_control() && c != '\t') {
        return Some("it holds a character that is not text".to_owned());
    }
    // The simulator runs what follows `*#` as a command, though the
    // line is a comment to everything else that reads it.
    if trimmed.starts_with("*#") {
        return Some(
            "it begins with `*#`, which the simulator runs as a command; a model holds none"
                .to_owned(),
        );
    }
    if trimmed.is_empty() || trimmed.starts_with('*') {
        return None;
    }
    if let Some(problem) = beyond_a_device(trimmed) {
        return Some(problem);
    }
    if trimmed.contains('"') {
        return Some(
            "it holds a quoted text, which is how a model names a file to read; a model here \
             names none"
                .to_owned(),
        );
    }
    let first = trimmed.chars().next().unwrap_or(' ');
    if first == '+' || first.is_ascii_alphabetic() {
        return None;
    }
    let word: String = trimmed
        .chars()
        .take_while(|c| !c.is_whitespace())
        .take(24)
        .collect();
    if first == '.' {
        if DESCRIBING.contains(&word.to_ascii_lowercase().as_str()) {
            return None;
        }
        return Some(format!(
            "`{word}` is no part of a device's description (a model holds only .model, \
             .param, .func, elements and comments), and a model with it is not taken"
        ));
    }
    Some(format!("`{word}` begins no line of a device's description"))
}

/// What keeps a model's text from being read as PSpice, if anything,
/// beyond what keeps it from being a model at all ([`line_problem`]).
/// A `U` line is digital logic to PSpice, some of it a stimulus read
/// from a file. A model here is of an analog device and has no use for
/// one, so none is taken, whatever ngspice would make of it.
pub fn pspice_problem(text: &str) -> Option<String> {
    text.lines().enumerate().find_map(|(number, line)| {
        line.trim_start().starts_with(['u', 'U']).then(|| {
            format!(
                "line {} of its text is a `U` device, which is digital logic to PSpice; \
                     a model read as PSpice holds none",
                number + 1
            )
        })
    })
}

impl Model {
    /// What keeps a model from being used, if anything: a name that is
    /// not one, a line in its text that is no part of a device's
    /// description, or more than its one device. A model that came from
    /// [`Library::parse`] has none; one read from somewhere else, such
    /// as a database someone else wrote, is asked.
    pub fn problem(&self) -> Option<String> {
        if let Some(problem) = name_problem(&self.name) {
            return Some(problem);
        }
        for (number, line) in self.text.lines().enumerate() {
            if let Some(problem) = line_problem(line) {
                return Some(format!("line {} of its text: {problem}", number + 1));
            }
        }
        if self.about.dialect == PSPICE
            && let Some(problem) = pspice_problem(&self.text)
        {
            return Some(problem);
        }
        // What is said about it is shown where it is listed: text only.
        let about = &self.about;
        let said = [
            &about.what,
            &about.source,
            &about.license,
            &about.imported,
            &about.note,
        ];
        let not_text = |text: &String| text.chars().any(char::is_control);
        if said.into_iter().any(not_text)
            || about.kinds.iter().any(not_text)
            || about.like.iter().any(not_text)
            || self.pins.iter().flatten().any(not_text)
        {
            return Some("what is said about it holds a character that is not text".to_owned());
        }
        // Its text is the one device it is named for, and nothing after.
        match Library::parse(&self.text) {
            Err(problem) => Some(problem),
            Ok(read) => {
                let same = read.models.len() == 1
                    && read
                        .models
                        .values()
                        .all(|found| found.name == self.name && found.kind == self.kind);
                (!same).then(|| "its text is not the one device it is named for".to_owned())
            }
        }
    }
}

impl Library {
    /// Reads a library. A line that starts with `+` continues the one
    /// before; comments and anything outside a model are left out. A
    /// model with a name that is not one, or with a line that is no part
    /// of a device's description, is an error ([`name_problem`],
    /// [`line_problem`]).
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
            if let Some(problem) = joined_problem(&model.text) {
                return Err(format!("the model {}: {problem}", model.name));
            }
            models.insert(key, model);
            Ok(())
        };
        for (number, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            let lower = trimmed.to_ascii_lowercase();
            // What a line that is kept must pass.
            let kept = || match line_problem(line) {
                Some(problem) => Err(format!("line {}: {problem}", number + 1)),
                None => Ok(()),
            };
            let named = |name: &str| match name_problem(name) {
                Some(problem) => Err(format!("line {}: {problem}", number + 1)),
                None => Ok(()),
            };
            let starts = |word: &str| {
                lower
                    .strip_prefix(word)
                    .is_some_and(|rest| rest.starts_with(char::is_whitespace) || rest.is_empty())
            };
            if let Some((model, true)) = &mut open {
                kept()?;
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
                    kept()?;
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
                named(name)?;
                kept()?;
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
                named(name)?;
                kept()?;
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
        Ok(Self {
            models,
            passives: BTreeMap::new(),
            tracks: BTreeMap::new(),
            wound: BTreeMap::new(),
            drivers: BTreeMap::new(),
            ranges: BTreeMap::new(),
            known: BTreeSet::new(),
            from: BTreeMap::new(),
            opamps: BTreeMap::new(),
            input_out: BTreeMap::new(),
        })
    }

    /// This library with what these parts state of their capacitors and
    /// inductors, in place of what it had.
    #[must_use]
    pub fn with_parts(mut self, parts: &[crate::parts::Part]) -> Self {
        self.passives = parts
            .iter()
            .filter_map(|part| Some((crate::parts::key(&part.id), part.passive()?)))
            .collect();
        self.tracks = parts
            .iter()
            .filter_map(|part| Some((crate::parts::key(&part.id), part.track()?)))
            .collect();
        self.wound = parts
            .iter()
            .filter_map(|part| Some((crate::parts::key(&part.id), part.wound()?)))
            .collect();
        self.drivers = parts
            .iter()
            .filter_map(|part| Some((crate::parts::key(&part.id), part.driver()?)))
            .collect();
        self.ranges = parts
            .iter()
            .filter_map(|part| Some((crate::parts::key(&part.id), part.ranges()?)))
            .collect();
        self.known = parts
            .iter()
            .map(|part| crate::parts::key(&part.id))
            .collect();
        self.from = parts
            .iter()
            .filter(|part| !part.from.is_empty())
            .map(|part| (crate::parts::key(&part.id), part.from.clone()))
            .collect();
        self.input_out = parts
            .iter()
            .filter_map(|part| {
                let out = match part.params.get("ib_direction")?.trim() {
                    "out" => true,
                    "in" => false,
                    _ => return None,
                };
                Some((crate::parts::key(&part.id), out))
            })
            .collect();
        self.opamps = parts
            .iter()
            .filter(|part| crate::reduced::device_of(&part.kind) == Some("opamp"))
            .map(|part| {
                let stated = crate::reduced::taken("opamp")
                    .iter()
                    .filter_map(|(name, _)| {
                        let value = part.number(name)?;
                        (value.is_finite() && value >= 0.0).then_some((*name, value))
                    })
                    .collect();
                (crate::parts::key(&part.id), stated)
            })
            .collect();
        self
    }

    /// Whether the input current of the op-amp of this id flows out of
    /// its inputs, where its record says which way it flows.
    pub fn input_current_out(&self, part: &str) -> Option<bool> {
        self.input_out.get(&crate::parts::key(part)).copied()
    }

    /// What the op-amp of this id states of itself: its gain-bandwidth,
    /// slew rate, gain, swing, input current, and the resistances and
    /// capacitance of its inputs and output, those of them its record
    /// has.
    pub fn opamp(&self, part: &str) -> Option<&BTreeMap<&'static str, f64>> {
        self.opamps.get(&crate::parts::key(part))
    }

    /// Whose the named figures of a part are, in words, where its
    /// record says it of every one of them and says the same: `its
    /// sheet's, read 2027-01-02`. Nothing where it does not, or says
    /// it of some only.
    pub fn whose(&self, part: &str, names: &[&str]) -> Option<String> {
        let from = self.from.get(&crate::parts::key(part))?;
        let first = from.get(*names.first()?)?;
        names
            .iter()
            .all(|name| {
                from.get(*name)
                    .is_some_and(|one| one.whose == first.whose && one.day == first.day)
            })
            .then(|| {
                crate::parts::FigureFrom {
                    whose: first.whose.clone(),
                    day: first.day.clone(),
                    ..crate::parts::FigureFrom::default()
                }
                .said()
            })
    }

    /// Whether the catalogue this library was given has a part of this
    /// id.
    pub fn knows(&self, part: &str) -> bool {
        self.known.contains(&crate::parts::key(part))
    }

    /// What the part of this id states of a transistor's ranges.
    pub fn ranges(&self, part: &str) -> Option<&crate::parts::Ranges> {
        self.ranges.get(&crate::parts::key(part))
    }

    /// What the part of this id states of a transformer's windings.
    pub fn wound(&self, part: &str) -> Option<&crate::parts::Wound> {
        self.wound.get(&crate::parts::key(part))
    }

    /// What the part of this id states of a loudspeaker.
    pub fn driver(&self, part: &str) -> Option<&crate::parts::Driver> {
        self.drivers.get(&crate::parts::key(part))
    }

    /// What the part of this id states of how a potentiometer is made.
    pub fn track(&self, part: &str) -> Option<&crate::parts::Track> {
        self.tracks.get(&crate::parts::key(part))
    }

    /// This library with what another has of parts.
    #[must_use]
    pub fn with_parts_of(mut self, other: &Self) -> Self {
        self.passives.clone_from(&other.passives);
        self.tracks.clone_from(&other.tracks);
        self.wound.clone_from(&other.wound);
        self.drivers.clone_from(&other.drivers);
        self.ranges.clone_from(&other.ranges);
        self.known.clone_from(&other.known);
        self.from.clone_from(&other.from);
        self.opamps.clone_from(&other.opamps);
        self.input_out.clone_from(&other.input_out);
        self
    }

    /// What the part of this id states of a capacitor or an inductor.
    pub fn passive(&self, part: &str) -> Option<&crate::parts::Passive> {
        self.passives.get(&crate::parts::key(part))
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
    #[test]
    fn a_model_s_line_describes_a_device_and_reaches_for_nothing() {
        use super::line_problem;
        for fine in [
            ".model DX D(IS=1n RS=0.6)",
            ".MODEL QX NPN (BF=400",
            "+ AF=1 KF=2e-15)",
            ".model J1 NJF(VTO=-1 BETA=1m)",
            ".subckt OP 1 2 3",
            "B1 3 0 V=tanh(V(1,2))",
            "* a comment with a word: file",
        ] {
            assert_eq!(line_problem(fine), None, "{fine}");
        }
        for (wrong, said) in [
            ("A1 [1] [2] reader", "an element made of code"),
            ("a1 %v([1]) filesrc", "an element made of code"),
            (".model reader filesource (file=/etc/passwd)", "filesource"),
            (".model run d_process (process_file=/bin/sh)", "d_process"),
            ("+ d_process(process_file=sh)", "d_process"),
            (".model s d_source(input_file=x)", "d_source"),
            (".model x mystery(a=1)", "not a kind of device"),
            (".model x(filesrc a=1)", "not a kind of device"),
            (".model x", "states its kind on its own line"),
            ("*#shell touch /tmp/x", "runs as a command"),
            ("  *# shell touch /tmp/x", "runs as a command"),
            ("* \u{1b}[2J", "not text"),
            ("* \u{9b}31m", "not text"),
        ] {
            let problem = line_problem(wrong).unwrap_or_default();
            assert!(problem.contains(said), "{wrong}: {problem}");
        }
    }

    use super::*;

    #[test]
    fn a_model_holds_only_what_describes_a_device() {
        // The simulator does what a deck says, and a model's text is put
        // in the deck as it is: none of these may be in one.
        for (body, why) in [
            (
                ".control\nshell touch /tmp/x\n.endc",
                "line 2: `.control` is no part",
            ),
            (".endc", "line 2: `.endc` is no part"),
            (".include /etc/passwd", "line 2: `.include` is no part"),
            (".INC other.lib", "line 2: `.INC` is no part"),
            ("  .lib other.lib tt", "line 2: `.lib` is no part"),
            (".csparam a=1", "line 2: `.csparam` is no part"),
            (".options temp=40", "line 2: `.options` is no part"),
            (".tran 1u 1m", "line 2: `.tran` is no part"),
            (".", "line 2: `.` is no part"),
            ("R1 a k 1k\n.control", "line 3: `.control` is no part"),
            ("!ls", "line 2: `!ls` begins no line"),
            ("1 a k", "line 2: `1` begins no line"),
            (
                "A1 a k src\n.model src filesource(file=\"/etc/passwd\")",
                "line 2: it begins with `a`, an element made of code",
            ),
            (
                "R1 a k 1k\n.model src filesource(file=/etc/passwd)",
                "line 3: it names `filesource`",
            ),
            (
                "R1 a k 1k \u{1b}[2J",
                "line 2: it holds a character that is not text",
            ),
        ] {
            let text = format!(".subckt X a k\n{body}\n.ends\n");
            let refused = Library::parse(&text).unwrap_err();
            assert!(refused.starts_with(why), "{body:?}: {refused}");
        }
        // In a .model too, and in what continues one.
        for (text, why) in [
            (
                ".model src filesource(file=\"x\")\n",
                "line 1: it names `filesource`",
            ),
            (
                ".model d1 D(IS=1e-14\n+ file=\"x\")\n",
                "line 2: it names `file`",
            ),
            // A word made of the end of one line and the start of the next.
            (
                ".model s d\n+_process(process_file=x)\n",
                "the model s: it names `d_process`",
            ),
            // With a comment at the end of the first of them, which the
            // simulator leaves out before it joins.
            (
                ".model s d ; x\n+_process(process_file=x)\n",
                "the model s: it names `d_process`",
            ),
            (
                ".model s d $ x\n+_process(process_file=x)\n",
                "the model s: it names `d_process`",
            ),
            (
                ".model s d // x\n+_process(process_file=x)\n",
                "the model s: it names `d_process`",
            ),
            (
                ".model s d $x\n+_process(process_file=x)\n",
                "the model s: it names `d_process`",
            ),
            (
                ".model s d(is=1$ fi\n+le=x)\n",
                "the model s: it names `file`",
            ),
            (
                ".model s d(is=1 fi;\n+le=x)\n",
                "the model s: it names `file`",
            ),
            (
                ".model s d(is=1 fi\n+le=x)\n",
                "the model s: it names `file`",
            ),
            (
                ".model d1 D(IS=1e-14\n+ note=\"x\")\n",
                "line 2: it holds a quoted text",
            ),
        ] {
            let refused = Library::parse(text).unwrap_err();
            assert!(refused.starts_with(why), "{text:?}: {refused}");
        }
        // Outside a model nothing is kept, so nothing there is refused:
        // a vendor's file has its own analyses around the models.
        let read =
            Library::parse(".control\nshell x\n.endc\n.include a.lib\n.model d1 D(IS=1e-14)\n")
                .unwrap();
        assert_eq!(read.get("d1").unwrap().text, ".model d1 D(IS=1e-14)\n");
        // What does describe a device passes.
        let fine = ".subckt X a k params: gain=2\n* a comment\n.param half={gain/2}\n\
                    .func twice(x) {2*x}\nR1 a k {twice(half)}\n+ tc1=0.001\n\
                    .model dx D(IS=1e-14)\nD1 a k dx\n.ends X\n";
        assert_eq!(
            Library::parse(fine).unwrap().get("X").unwrap().problem(),
            None
        );
    }

    #[test]
    fn a_model_has_a_name_that_is_only_a_name() {
        for (name, why) in [
            ("/tmp/evil", "line 1: `/tmp/evil` is not a name for a model"),
            ("../../x", "line 1: `../../x` is not a name for a model"),
            ("..", "line 1: `..` is not a name for a model"),
            (".hidden", "line 1: `.hidden` is not a name for a model"),
            ("a\\b", "line 1: `a\\b` is not a name for a model"),
            ("a;b", "line 1: `a;b` is not a name for a model"),
            ("-rf", "line 1: `-rf` is not a name for a model"),
        ] {
            let refused = Library::parse(&format!(".model {name} SW(RON=1)\n")).unwrap_err();
            assert!(refused.starts_with(why), "{name}: {refused}");
            let refused = Library::parse(&format!(".subckt {name} a k\n.ends\n")).unwrap_err();
            assert!(refused.starts_with(why), "{name}: {refused}");
        }
        let long = "A".repeat(65);
        let refused = Library::parse(&format!(".model {long} D\n")).unwrap_err();
        assert_eq!(
            refused,
            "line 1: a model's name is at most 64 characters, and this one has 65"
        );
        for name in [
            "1N4148",
            "BC549C",
            "TL072_CLASS",
            "Q2N5088-A",
            "12AX7.half",
            "KT88+",
        ] {
            assert!(
                Library::parse(&format!(".model {name} D\n")).is_ok(),
                "{name}"
            );
            assert_eq!(name_problem(name), None);
        }
        // Every model that comes with the app passes what an imported one must.
        for model in Library::generic().models() {
            assert_eq!(model.problem(), None, "{}", model.name);
        }
    }

    #[test]
    fn a_model_from_elsewhere_is_asked_what_a_parsed_one_was() {
        let sound = Library::parse(".model d1 D(IS=1e-14)\n").unwrap();
        let sound = sound.get("d1").unwrap();
        assert_eq!(sound.problem(), None);
        let with = |name: &str, text: &str| Model {
            name: name.to_owned(),
            text: text.to_owned(),
            ..sound.clone()
        };
        let said = |model: Model| model.problem().unwrap();
        assert!(said(with("/tmp/evil", ".model /tmp/evil D\n")).contains("is not a name"));
        assert!(
            said(with("d1", ".model d1 D\n.control\nshell x\n.endc\n"))
                .starts_with("line 2 of its text: `.control` is no part")
        );
        // Its text is its own device and no other.
        assert_eq!(
            said(with("d1", ".model d2 D\n")),
            "its text is not the one device it is named for"
        );
        assert_eq!(
            said(with("d1", ".model d1 D\n.model d2 D\n")),
            "its text is not the one device it is named for"
        );
        assert_eq!(
            said(with("d1", "")),
            "its text is not the one device it is named for"
        );
        // What is said about it is text too, in every place it is said.
        let mut told = sound.clone();
        told.about.note = "measured\u{1b}[2J".to_owned();
        assert!(said(told).contains("not text"));
        let mut told = sound.clone();
        told.about.like = vec!["1N4148\u{9b}31m".to_owned()];
        assert!(said(told).contains("not text"));
        let mut told = sound.clone();
        told.pins = Some(vec!["in\u{7}".to_owned()]);
        assert!(said(told).contains("not text"));
    }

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

    /// A model read as PSpice is a model first: what names a file,
    /// runs a command or is no device is refused whichever way it is
    /// read. Read as PSpice it also holds no `U` device, which is
    /// digital logic there and may be a stimulus read from a file.
    #[test]
    fn a_model_read_as_pspice_holds_what_a_model_holds_and_no_digital_device() {
        for line in [
            ".control",
            "*# shell touch x",
            ".include \"other.lib\"",
            ".lib other.lib",
            ".stimlib other.stl",
            ".stimulus s pwl",
            ".probe",
            ".options ngbehavior=psa",
            ".csparam x=1",
            "A1 in out filesrc",
            ".model f filesource(file=x)",
        ] {
            assert!(line_problem(line).is_some(), "{line}");
        }
        assert_eq!(pspice_problem(".subckt A 1 2\nR1 1 2 1k\n.ends\n"), None);
        let digital = ".subckt A 1 2\nR1 1 2 1k\n u1 stim(1,1) p g 2 io tv\n.ends\n";
        assert_eq!(
            pspice_problem(digital).unwrap(),
            "line 3 of its text is a `U` device, which is digital logic to PSpice; a model \
             read as PSpice holds none"
        );
        let mut model = Library::parse(digital).unwrap().get("A").unwrap().clone();
        assert_eq!(model.problem(), None);
        model.about.dialect = PSPICE.to_owned();
        assert!(model.problem().unwrap().contains("`U` device"));
    }
}
