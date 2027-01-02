//! The parts catalogue: real parts, with what a designer needs to choose
//! one. A part is a record, not a model: it says what can be bought, what
//! it withstands and which model simulates it.
//!
//! Here are the record, its checks, the question a search asks and the
//! seed that comes with the app. Nothing here reads or writes; the
//! records are rows of `bench.sqlite`, written by the backend.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::circuit::{Unit, closest_kind, kind_named, parse_quantity};

/// The seed, as it is in the repository.
const SEED: &str = include_str!("../parts/seed.json");

/// What the seed of an earlier build stated where this one states
/// otherwise.
const SEED_WAS: &str = include_str!("../parts/seed-was.json");

/// The longest an id, and a parameter's name, may be.
pub const LONGEST_NAME: usize = 64;
/// The longest a line of text in a record may be.
pub const LONGEST_TEXT: usize = 2000;

/// One part of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    /// What it is called here: the part number where that is enough
    /// (`TL072`), or a name for a class (`R-MF-0.25W-1`).
    pub id: String,
    /// The kind of component it is, as a circuit writes it.
    pub kind: String,
    /// Who makes it; `any` for a class that many do.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub manufacturer: String,
    /// The maker's number for it, as one orders it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub number: String,
    /// What matters for its kind, by name: see [`PARAMS`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
    /// The address of its datasheet.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub datasheet: String,
    /// The SPICE model that simulates it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// The parts that can stand in for it, and it for them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternates: Vec<String>,
    /// Where the record came from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// The day it was added.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub added: String,
    /// What the live engine plays for it, and where that came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<crate::reduced::Reduced>,
    /// Whose each parameter's value is, by the parameter's name: a
    /// parameter with no entry does not say.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub from: BTreeMap<String, FigureFrom>,
}

/// Whose a figure can be: read on the maker's sheet, measured on the
/// part in hand, read from a model, or typed with nothing to show for
/// it.
pub const WHOSE: [&str; 4] = ["sheet", "measured", "model", "typed"];

/// Which point of a part's spread a figure is.
pub const POINTS: [&str; 3] = ["typical", "least", "most"];

/// Whose one figure of a record is, and where and when it was got. All
/// but `whose` may be left out.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FigureFrom {
    /// One of [`WHOSE`].
    pub whose: String,
    /// Where it was read, where that is not the record's datasheet.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    /// The day it was read or measured: `2027-01-02`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub day: String,
    /// The conditions it holds under, in words: `100 µA, 5 V`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub at: String,
    /// One of [`POINTS`], where that is known.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub point: String,
}

impl FigureFrom {
    /// In words, after a figure: `its sheet's, typical, at 100 µA, read
    /// 2027-01-02`.
    pub fn said(&self) -> String {
        let (whose, got) = match self.whose.as_str() {
            "sheet" => ("its sheet's", "read"),
            "measured" => ("measured on the part", "on"),
            "model" => ("its model's", "read"),
            _ => ("typed, with no source", "on"),
        };
        let mut said = whose.to_owned();
        if !self.point.is_empty() {
            said.push_str(&format!(", {}", self.point));
        }
        if !self.at.is_empty() {
            said.push_str(&format!(", at {}", self.at));
        }
        if !self.day.is_empty() {
            said.push_str(&format!(", {got} {}", self.day));
        }
        if !self.address.is_empty() {
            said.push_str(&format!(", {}", self.address));
        }
        said
    }

    fn problems(&self, name: &str) -> Vec<String> {
        let mut found = Vec::new();
        if !WHOSE.contains(&self.whose.as_str()) {
            found.push(format!("whose {name} is: one of {}", WHOSE.join(", ")));
        }
        if !self.point.is_empty() && !POINTS.contains(&self.point.as_str()) {
            found.push(format!(
                "which point {name} is: one of {}",
                POINTS.join(", ")
            ));
        }
        if !self.day.is_empty() && !crate::reference::is_day(&self.day) {
            found.push(format!("the day {name} was got is written like 2027-01-02"));
        }
        if !self.address.is_empty() && !is_address(&self.address) {
            found.push(format!(
                "where {name} was read is an address that begins http:// or https://, with no \
                 spaces"
            ));
        }
        found.extend(text_problem(&format!("the conditions of {name}"), &self.at));
        found
    }
}

/// The ranges a transistor's record states, each from its least to its
/// most, as sizes: a cut-off voltage of -0.3 V to -1.5 V is 0.3 to 1.5.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Ranges {
    /// A bipolar transistor's current gain.
    pub gain: Option<(f64, f64)>,
    /// The collector current that gain is stated at, in amperes.
    pub gain_at: Option<f64>,
    /// A JFET's saturation current, in amperes.
    pub idss: Option<(f64, f64)>,
    /// A JFET's cut-off voltage, in volts.
    pub cut_off: Option<(f64, f64)>,
}

impl Ranges {
    /// The point of a range a nominal run takes: its middle by ratio,
    /// as far above the least as it is under the most in proportion.
    /// A sheet that states a least and a most and no typical figure
    /// says no more; gains and currents lie nearer so than evenly.
    pub fn middle((least, most): (f64, f64)) -> f64 {
        (least * most).sqrt()
    }

    /// The collector current a gain is taken to be stated at where the
    /// record does not say: ours, a small-signal stage's.
    pub const GAIN_AT: f64 = 1e-3;
}

/// How a parameter's value is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// A quantity with its unit, written as on a schematic: `400`, `625m`.
    Of(Unit),
    /// A quantity in the unit of the part's own value: ohms for a
    /// resistor, farads for a capacitor.
    Value,
    /// A share of a hundred: `1%`.
    Percent,
    /// A plain number.
    Number,
    /// Words.
    Text,
}

/// A parameter the catalogue knows the meaning of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub measure: Measure,
    pub what: &'static str,
}

const fn param(name: &'static str, measure: Measure, what: &'static str) -> Param {
    Param {
        name,
        measure,
        what,
    }
}

/// The parameters with a meaning. A part may have others; they are words.
pub const PARAMS: [Param; 48] = [
    param(
        "voltage",
        Measure::Of(Unit::Volt),
        "the most voltage it is rated for: a capacitor's working voltage, a resistor's limit, a \
         transistor's collector to emitter or drain to source, a diode's in reverse",
    ),
    param(
        "power",
        Measure::Of(Unit::Watt),
        "the most power it may dissipate, in watts",
    ),
    param(
        "current",
        Measure::Of(Unit::Ampere),
        "the most current it carries",
    ),
    param(
        "tolerance",
        Measure::Percent,
        "how far from its value it may be",
    ),
    param("value_min", Measure::Value, "the least value it is made in"),
    param(
        "value_max",
        Measure::Value,
        "the greatest value it is made in",
    ),
    param(
        "series",
        Measure::Text,
        "the series its values come from: E12, E24, E96",
    ),
    param("dielectric", Measure::Text, "what a capacitor is made of"),
    param("package", Measure::Text, "its case"),
    param(
        "confirmed",
        Measure::Text,
        "the page of its maker or of a seller its number was confirmed on, written by `daudio \
         parts confirm`",
    ),
    param("confirmed_on", Measure::Text, "the day that page was read"),
    param(
        "lifecycle",
        Measure::Text,
        "whether it is still made, as a page said: active, nrnd (not recommended for new \
         designs), last_buy or obsolete",
    ),
    param(
        "pinout",
        Measure::Text,
        "its pins from left to right, flat side or label facing: EBC, CBE, DSG",
    ),
    param(
        "taper",
        Measure::Text,
        "how a potentiometer's resistance follows its rotation: A logarithmic, B linear, C \
         reverse logarithmic",
    ),
    param(
        "gain_min",
        Measure::Number,
        "the least current gain (hFE) of its class",
    ),
    param(
        "gain_max",
        Measure::Number,
        "the greatest current gain (hFE) of its class",
    ),
    param(
        "gain_at",
        Measure::Of(Unit::Ampere),
        "the collector current its sheet states that gain at. Simulated: a run gives the \
         transistor the middle of its range there",
    ),
    param(
        "idss_min",
        Measure::Of(Unit::Ampere),
        "the least drain current with the gate at the source",
    ),
    param(
        "idss_max",
        Measure::Of(Unit::Ampere),
        "the greatest drain current with the gate at the source",
    ),
    param(
        "vgs_off_min",
        Measure::Of(Unit::Volt),
        "the lowest gate voltage that cuts it off",
    ),
    param(
        "vgs_off_max",
        Measure::Of(Unit::Volt),
        "the highest gate voltage that cuts it off",
    ),
    param(
        "zener_voltage",
        Measure::Of(Unit::Volt),
        "the voltage a zener holds",
    ),
    param(
        "channels",
        Measure::Number,
        "how many amplifiers or sections are in one case",
    ),
    param(
        "supply_max",
        Measure::Of(Unit::Volt),
        "the most voltage between its supply pins",
    ),
    param(
        "gbw",
        Measure::Of(Unit::Hertz),
        "the gain-bandwidth product",
    ),
    param(
        "slew",
        Measure::Number,
        "the slew rate, in volts a microsecond",
    ),
    param(
        "aol",
        Measure::Number,
        "an op-amp's gain with no feedback, at rest, in decibels",
    ),
    param(
        "swing",
        Measure::Of(Unit::Volt),
        "how far short of each supply an op-amp's output stops",
    ),
    param(
        "ib",
        Measure::Of(Unit::Ampere),
        "the current each input of an op-amp takes",
    ),
    param(
        "ib_direction",
        Measure::Text,
        "which way that current flows: `in` (into the inputs, as with an NPN input stage) or \
         `out` (out of them, as with a PNP one). Simulated; a record with none is run with it \
         flowing in, and the run says that is assumed",
    ),
    param(
        "rin",
        Measure::Of(Unit::Ohm),
        "the resistance between an op-amp's inputs",
    ),
    param(
        "cin",
        Measure::Of(Unit::Farad),
        "the capacitance between an op-amp's inputs",
    ),
    param(
        "rout",
        Measure::Of(Unit::Ohm),
        "the resistance of an op-amp's output, with no feedback",
    ),
    param(
        "tj_max",
        Measure::Number,
        "the hottest its junction may be, in degrees Celsius",
    ),
    param(
        "rth_jc",
        Measure::Number,
        "the thermal resistance from its junction to its case, in kelvin a watt",
    ),
    param(
        "rth_ja",
        Measure::Number,
        "the thermal resistance from its junction to the air with no heatsink, in kelvin a watt",
    ),
    param(
        "rth_sa",
        Measure::Number,
        "a heatsink's thermal resistance to still air, in kelvin a watt",
    ),
    param(
        "temp_max",
        Measure::Number,
        "the hottest the air about it may be, where it may dissipate nothing, in degrees Celsius",
    ),
    param(
        "derate_above",
        Measure::Number,
        "the air's temperature above which it may dissipate less than its `power`, falling in a \
         line to nothing at `temp_max`, in degrees Celsius",
    ),
    param(
        "density",
        Measure::Number,
        "a material's mass for its volume, in kilograms a cubic metre",
    ),
    param(
        "thermal_conductivity",
        Measure::Number,
        "how well a material carries heat, in watts a metre and kelvin",
    ),
    param(
        "specific_heat",
        Measure::Number,
        "the heat a kilogram of a material takes to warm by a kelvin, in joules",
    ),
    param(
        "emissivity_bare",
        Measure::Number,
        "how much of a black body's heat a material's bare surface radiates, from 0 to 1",
    ),
    param(
        "emissivity_painted",
        Measure::Number,
        "the same with paint, powder coat or varnish on it",
    ),
    param("emissivity_anodised", Measure::Number, "the same anodised"),
    param(
        "conducts",
        Measure::Text,
        "whether a material conducts electricity, and so screens what is inside it: yes or no",
    ),
    param(
        "cost_per_kg",
        Measure::Text,
        "what a kilogram of a material costs, as money is written: 4.20",
    ),
    param(
        "cost_currency",
        Measure::Text,
        "the currency of `cost_per_kg`: EUR",
    ),
];

/// Kinds of part that the catalogue has and no circuit does: they are
/// not components, and are chosen for something a circuit has.
pub const CATALOGUE_ONLY: [&str; 3] = ["heatsink", "material", SPEAKER];

/// The kind of a loudspeaker's record: what an output's speaker load
/// names as its `part`.
pub const SPEAKER: &str = "speaker";

/// Further ones: `mu` is here and not above only to keep tubes together.
const MORE: [Param; 30] = [
    param(
        "primary_inductance",
        Measure::Of(Unit::Henry),
        "a transformer's primary's inductance, as its sheet states it. Simulated",
    ),
    param(
        "primary_dcr",
        Measure::Of(Unit::Ohm),
        "the resistance of a transformer's whole primary winding to a direct current. Simulated",
    ),
    param(
        "secondary_dcr",
        Measure::Of(Unit::Ohm),
        "the resistance of a transformer's whole secondary winding to a direct current. Simulated",
    ),
    param(
        "leakage_inductance",
        Measure::Of(Unit::Henry),
        "a transformer's leakage inductance: what its primary measures with its secondary \
         shorted. Simulated, as the coupling between the sides",
    ),
    param(
        "saturation_flux",
        Measure::Number,
        "where a transformer's core saturates: the flux its whole primary links, in \
         volt-seconds, at which the core takes twice the current the primary's inductance \
         says. Measured, or from its maker's curve. Simulated",
    ),
    param(
        "rated_power",
        Measure::Of(Unit::Watt),
        "the power a transformer's maker rates it to pass at its lowest rated frequency \
         (`rated_frequency`). With that frequency, says where its core is taken to saturate \
         when no `saturation_flux` is stated. Simulated",
    ),
    param(
        "rated_frequency",
        Measure::Of(Unit::Hertz),
        "the lowest frequency a transformer's maker rates it to pass its `rated_power` at",
    ),
    param(
        "re",
        Measure::Of(Unit::Ohm),
        "a loudspeaker's voice coil's resistance to a direct current (Re). Simulated",
    ),
    param(
        "le",
        Measure::Of(Unit::Henry),
        "a loudspeaker's voice coil's inductance (Le). Simulated",
    ),
    param(
        "fs",
        Measure::Of(Unit::Hertz),
        "where a loudspeaker's cone resonates in free air (fs). Simulated",
    ),
    param(
        "qms",
        Measure::Number,
        "a loudspeaker's mechanical Q at that resonance (Qms). Simulated",
    ),
    param(
        "qes",
        Measure::Number,
        "a loudspeaker's electrical Q at that resonance (Qes). Simulated, with `re` and `qms`, \
         as how high its impedance rises there",
    ),
    param(
        "taper_mid",
        Measure::Percent,
        "the share of a potentiometer's track between pin 1 and the wiper at half its rotation, \
         as its sheet states it: some 15% for an audio taper, 50% for a linear one",
    ),
    param(
        "taper_mid_min",
        Measure::Percent,
        "the least that share may be, by its sheet",
    ),
    param(
        "taper_mid_max",
        Measure::Percent,
        "the greatest that share may be, by its sheet",
    ),
    param(
        "end_resistance",
        Measure::Of(Unit::Ohm),
        "what is left between a potentiometer's wiper and an end of its track when it is \
         turned all the way there (its residual resistance)",
    ),
    param("mu", Measure::Number, "a triode's amplification factor"),
    param(
        "point_plate",
        Measure::Of(Unit::Volt),
        "the plate voltage of the operating point a tube's sheet states its figures at. A \
         model's figures are measured there (`daudio models verify`)",
    ),
    param(
        "point_grid",
        Measure::Of(Unit::Volt),
        "the control grid's voltage at that operating point, against the cathode: `-2`",
    ),
    param(
        "point_grid_min",
        Measure::Of(Unit::Volt),
        "where a sheet states that grid voltage from and to and no one figure, the end \
         furthest from the cathode: `-13.5`. With `point_grid_max`, and no `point_grid`, a \
         model is measured at the middle of the two",
    ),
    param(
        "point_grid_max",
        Measure::Of(Unit::Volt),
        "the end of that range nearest the cathode: `-10`",
    ),
    param(
        "point_screen",
        Measure::Of(Unit::Volt),
        "a pentode's screen voltage at that operating point",
    ),
    param(
        "plate_current",
        Measure::Of(Unit::Ampere),
        "the plate current a tube's sheet states at that operating point",
    ),
    param(
        "screen_current",
        Measure::Of(Unit::Ampere),
        "the screen current a pentode's sheet states at that operating point",
    ),
    param(
        "gm",
        Measure::Number,
        "the transconductance a tube's sheet states at that operating point, in milliamperes \
         a volt as sheets have it: `1.6`",
    ),
    param(
        "plate_resistance",
        Measure::Of(Unit::Ohm),
        "the plate resistance a tube's sheet states at that operating point",
    ),
    param(
        "esr",
        Measure::Of(Unit::Ohm),
        "a capacitor's equivalent series resistance, as its sheet states it (most state it at \
         100 Hz or 120 Hz, or at 100 kHz): it is simulated in series with the capacitor",
    ),
    param(
        "leakage",
        Measure::Of(Unit::Ampere),
        "the current a capacitor leaks at its rated `voltage`: the two make the resistance that \
         is simulated across it",
    ),
    param(
        "insulation",
        Measure::Of(Unit::Ohm),
        "a capacitor's insulation resistance: it is simulated across the capacitor",
    ),
    param(
        "dcr",
        Measure::Of(Unit::Ohm),
        "the resistance of an inductor's winding: it is simulated in series with the inductor",
    ),
];

/// What a part's record states of a capacitor or an inductor besides
/// its value, as a netlist writes it: a resistance in series with it,
/// and one across it. Only what the record states; nothing is assumed
/// for a part that states none.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Passive {
    /// A capacitor's `esr`, or an inductor's `dcr`, in ohms.
    pub series: Option<f64>,
    /// A capacitor's `insulation`, or its rated `voltage` over its
    /// `leakage`, in ohms.
    pub across: Option<f64>,
}

/// What a part's record states of how a potentiometer is made.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Track {
    /// The share of the track between pin 1 and the wiper at half its
    /// rotation, from 0 to 1: the record's `taper_mid`, or the middle
    /// of the range it states.
    pub mid: Option<f64>,
    /// The least and the most that share may be.
    pub mid_range: Option<(f64, f64)>,
    /// Its `end_resistance`, in ohms.
    pub end: Option<f64>,
}

/// What a part's record states of a transformer's windings.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Wound {
    /// Its `primary_inductance`, in henries.
    pub henries: Option<f64>,
    /// Its `primary_dcr` and `secondary_dcr`, in ohms.
    pub primary_ohms: Option<f64>,
    pub secondary_ohms: Option<f64>,
    /// Its `leakage_inductance`, in henries, seen from the primary.
    pub leakage: Option<f64>,
    /// Its `saturation_flux`, in volt-seconds across the whole primary.
    pub knee: Option<f64>,
    /// Its `rated_power` in watts at its `rated_frequency` in hertz,
    /// where it states both.
    pub rated: Option<(f64, f64)>,
}

/// What a part's record states of a loudspeaker, as its sheet's
/// small-signal figures have it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Driver {
    /// Its voice coil's resistance (`re`) in ohms and inductance (`le`)
    /// in henries.
    pub re: Option<f64>,
    pub le: Option<f64>,
    /// Where its cone resonates (`fs`), in hertz.
    pub fs: Option<f64>,
    /// Its mechanical and electrical Q there.
    pub qms: Option<f64>,
    pub qes: Option<f64>,
}

impl Driver {
    /// What the cone's resonance adds to the voice coil's resistance at
    /// its peak, in ohms: `re` times `qms` over `qes`. All three or
    /// nothing.
    pub fn cone_ohms(&self) -> Option<f64> {
        Some(self.re? * self.qms? / self.qes?)
    }
}

impl Passive {
    /// What it is, in words, for a component of this reference.
    pub fn said(&self, kind: &str) -> String {
        let mut parts = Vec::new();
        if let Some(ohms) = self.series {
            parts.push(format!(
                "{} in series ({})",
                crate::results::eng(ohms, "Ω"),
                if kind == "inductor" {
                    "its winding"
                } else {
                    "its ESR"
                }
            ));
        }
        if let Some(ohms) = self.across {
            parts.push(format!(
                "{} across it (its leakage)",
                crate::results::eng(ohms, "Ω")
            ));
        }
        parts.join(" and ")
    }
}

/// The parameter of this name, if it has a meaning.
pub fn param_named(name: &str) -> Option<&'static Param> {
    PARAMS.iter().chain(&MORE).find(|param| param.name == name)
}

/// Every parameter with a meaning.
pub fn params() -> impl Iterator<Item = &'static Param> {
    PARAMS.iter().chain(&MORE)
}

/// The unit of the value of a component of this kind.
pub fn value_unit(kind: &str) -> Option<Unit> {
    match kind {
        "resistor" | "potentiometer" | "trimmer" => Some(Unit::Ohm),
        "capacitor" | "capacitor_polarized" => Some(Unit::Farad),
        "inductor" => Some(Unit::Henry),
        _ => None,
    }
}

/// A parameter's value as a number, for a part of this kind; `None` if it
/// is words, or is not written as its measure is.
pub fn number(kind: &str, name: &str, text: &str) -> Option<f64> {
    let text = text.trim();
    let measure = param_named(name).map_or(Measure::Text, |param| param.measure);
    let found = match measure {
        Measure::Of(unit) => parse_quantity(text, unit),
        Measure::Value => parse_quantity(text, value_unit(kind)?),
        Measure::Percent => text.strip_suffix('%')?.trim().parse().ok(),
        Measure::Number | Measure::Text => text.parse().ok(),
    };
    found.filter(|number: &f64| number.is_finite())
}

/// What is wrong with a name for a part or a parameter, if anything.
fn name_problem(name: &str, what: &str) -> Option<String> {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+');
    if name.is_empty() {
        return Some(format!("{what} is empty"));
    }
    if name.chars().count() > LONGEST_NAME {
        return Some(format!(
            "{what} is at most {LONGEST_NAME} characters, and this one has {}",
            name.chars().count()
        ));
    }
    let begins = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric());
    if !begins || !name.chars().all(fits) {
        return Some(format!(
            "`{}` is not {what}: use letters, digits, `_`, `-`, `.` and `+`, beginning with a \
             letter or a digit",
            name.replace(|c: char| c.is_control(), " ")
        ));
    }
    None
}

/// What is wrong with an id, if anything. It is in commands, in circuit
/// files and in the name of a file in the trash.
pub fn id_problem(id: &str) -> Option<String> {
    name_problem(id, "a part's id")
}

/// Whether this is an address on the web, and nothing more: it is shown
/// as a link.
pub fn is_address(address: &str) -> bool {
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"));
    let plain = !address
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '<' | '>'));
    plain && rest.is_some_and(|rest| !rest.is_empty()) && address.len() <= LONGEST_TEXT
}

/// What is wrong with a line of text in a record, if anything.
fn text_problem(what: &str, text: &str) -> Option<String> {
    if text.chars().any(char::is_control) {
        return Some(format!(
            "{what} is one line of text, and this has a line break or a character that is not \
             text"
        ));
    }
    if text.chars().count() > LONGEST_TEXT {
        return Some(format!("{what} is at most {LONGEST_TEXT} characters"));
    }
    None
}

impl Part {
    /// Everything about the record that cannot be kept, in words. Whether
    /// its model and its alternates exist is for whoever has the library
    /// and the catalogue.
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        found.extend(id_problem(&self.id));
        if kind_named(&self.kind).is_none() && !CATALOGUE_ONLY.contains(&self.kind.as_str()) {
            found.push(match closest_kind(&self.kind) {
                Some(close) => format!(
                    "`{}` is not a kind of component; did you mean `{close}`?",
                    self.kind
                ),
                None if self.kind.is_empty() => "a part has a kind: resistor, capacitor, npn, \
                                                 opamp, ... (`daudio circuit kinds`)"
                    .to_owned(),
                None => format!(
                    "`{}` is not a kind of component; see `daudio circuit kinds`",
                    self.kind.replace(|c: char| c.is_control(), " ")
                ),
            });
        }
        for (what, text) in [
            ("the manufacturer", &self.manufacturer),
            ("the part number", &self.number),
            ("the notes", &self.notes),
            ("the source", &self.source),
            ("the day it was added", &self.added),
        ] {
            found.extend(text_problem(what, text));
        }
        if !self.datasheet.is_empty() && !is_address(&self.datasheet) {
            found.push(
                "the datasheet is an address that begins http:// or https://, with no spaces"
                    .to_owned(),
            );
        }
        if !self.model.is_empty()
            && let Some(problem) = crate::models::name_problem(&self.model)
        {
            found.push(problem);
        }
        if let Some(live) = &self.live {
            found.extend(
                live.problems()
                    .into_iter()
                    .map(|problem| format!("its live figures: {problem}")),
            );
            if crate::reduced::device_of(&self.kind) != Some(live.device.as_str()) {
                found.push(format!(
                    "its live figures are of a device ({}) that does not play a {}",
                    live.device.replace(|c: char| c.is_control(), " "),
                    self.kind.replace(|c: char| c.is_control(), " ")
                ));
            }
        }
        if let Some(way) = self.params.get("ib_direction")
            && !matches!(way.trim(), "in" | "out")
        {
            found.push(
                "ib_direction is `in` (the current flows into the inputs) or `out` (out of \
                 them)"
                    .to_owned(),
            );
        }
        for (name, from) in &self.from {
            if self.params.contains_key(name) {
                found.extend(from.problems(name));
            } else {
                found.push(format!(
                    "whose `{}` is cannot be said: the record has no such parameter",
                    name.replace(|c: char| c.is_control(), " ")
                ));
            }
        }
        for (name, text) in &self.params {
            let plain = !name.is_empty()
                && name.len() <= LONGEST_NAME
                && name.starts_with(|c: char| c.is_ascii_lowercase())
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            if !plain {
                found.push(format!(
                    "`{}` is not a parameter's name: use small letters, digits and `_`, \
                     beginning with a letter",
                    name.replace(|c: char| c.is_control(), " ")
                ));
                continue;
            }
            if text.trim().is_empty() {
                found.push(format!("{name} has no value"));
                continue;
            }
            if let Some(problem) = text_problem(name, text) {
                found.push(problem);
                continue;
            }
            let Some(param) = param_named(name) else {
                continue;
            };
            if param.measure == Measure::Text || number(&self.kind, name, text).is_some() {
                continue;
            }
            found.push(match param.measure {
                Measure::Of(unit) => format!(
                    "{name} is a {}, such as {}; `{text}` is not one",
                    unit.quantity(),
                    unit.examples()
                ),
                Measure::Value => match value_unit(&self.kind) {
                    Some(unit) => format!(
                        "{name} is a {}, such as {}; `{text}` is not one",
                        unit.quantity(),
                        unit.examples()
                    ),
                    None => format!(
                        "{name} is for a part with a value (a resistor, a capacitor, an \
                         inductor), and this is {}",
                        kind_named(&self.kind).map_or("not one", |kind| kind.phrase)
                    ),
                },
                Measure::Percent => {
                    format!("{name} is a percentage, such as 1% or 20%; `{text}` is not one")
                }
                Measure::Number | Measure::Text => {
                    format!("{name} is a number; `{text}` is not one")
                }
            });
        }
        // A range the right way round.
        let least: Vec<&String> = self.params.keys().filter(|n| n.ends_with("_min")).collect();
        for low in least {
            let high = format!("{}_max", low.trim_end_matches("_min"));
            let read = |name: &str| {
                self.params
                    .get(name)
                    .and_then(|text| number(&self.kind, name, text))
            };
            if let (Some(a), Some(b)) = (read(low), read(&high))
                && a > b
            {
                found.push(format!(
                    "{low} ({}) is above {high} ({})",
                    self.params[low], self.params[&high]
                ));
            }
        }
        let mut seen: Vec<String> = Vec::new();
        for other in &self.alternates {
            if let Some(problem) = id_problem(other) {
                found.push(format!("an alternate: {problem}"));
            } else if other.eq_ignore_ascii_case(&self.id) {
                found.push("a part is not an alternate of itself".to_owned());
            } else if seen.contains(&other.to_ascii_lowercase()) {
                found.push(format!("{other} is given as an alternate twice"));
            }
            seen.push(other.to_ascii_lowercase());
        }
        found
    }

    /// A parameter as a number, if it has one that reads as one.
    pub fn number(&self, name: &str) -> Option<f64> {
        number(&self.kind, name, self.params.get(name)?)
    }

    /// What the record states of how a potentiometer is made; nothing
    /// for another kind, or for a record that states none of it.
    pub fn track(&self) -> Option<Track> {
        if !matches!(self.kind.as_str(), "potentiometer" | "trimmer") {
            return None;
        }
        let share = |name: &str| {
            self.number(name)
                .filter(|percent| (1.0..=99.0).contains(percent))
                .map(|percent| percent / 100.0)
        };
        let mid_range = match (share("taper_mid_min"), share("taper_mid_max")) {
            (Some(least), Some(most)) if least <= most => Some((least, most)),
            _ => None,
        };
        let track = Track {
            mid: share("taper_mid")
                .or_else(|| mid_range.map(|(least, most)| f64::midpoint(least, most))),
            mid_range,
            end: self
                .number("end_resistance")
                .filter(|ohms| (0.0..=1e4).contains(ohms)),
        };
        (track != Track::default()).then_some(track)
    }

    /// What the record states of a transformer's windings; nothing for
    /// another kind, or for a record that states none of it.
    pub fn wound(&self) -> Option<Wound> {
        if self.kind != "transformer" {
            return None;
        }
        let stated = |name: &str| self.number(name).filter(|value| *value > 0.0);
        let wound = Wound {
            henries: stated("primary_inductance"),
            primary_ohms: stated("primary_dcr"),
            secondary_ohms: stated("secondary_dcr"),
            leakage: stated("leakage_inductance"),
            knee: stated("saturation_flux"),
            rated: stated("rated_power").zip(stated("rated_frequency")),
        };
        (wound != Wound::default()).then_some(wound)
    }

    /// What the record states of a loudspeaker; nothing for another
    /// kind, or for a record that states none of it. Each figure within
    /// what a load may say of itself.
    pub fn driver(&self) -> Option<Driver> {
        if self.kind != SPEAKER {
            return None;
        }
        let within = |name: &str, least: f64, most: f64| {
            self.number(name)
                .filter(|value| (least..=most).contains(value))
        };
        let driver = Driver {
            re: within("re", 1e-3, 1e4),
            le: within("le", 1e-9, 1e4),
            fs: within("fs", 1.0, 20e3),
            qms: within("qms", 0.1, 100.0),
            qes: within("qes", 0.01, 100.0),
        };
        (driver != Driver::default()).then_some(driver)
    }

    /// What the record states of a transistor that a run uses in place
    /// of its class's figure: the range of a bipolar transistor's
    /// gain, or of a JFET's saturation current and cut-off voltage
    /// (both, or neither: one without the other makes no device).
    /// Nothing for another kind, or for a record that states none.
    pub fn ranges(&self) -> Option<Ranges> {
        let range = |least: &str, most: &str| {
            let (a, b) = (self.number(least)?.abs(), self.number(most)?.abs());
            let (least, most) = (a.min(b), a.max(b));
            (least > 0.0 && most.is_finite()).then_some((least, most))
        };
        let ranges = match self.kind.as_str() {
            "npn" | "pnp" => Ranges {
                gain: range("gain_min", "gain_max"),
                gain_at: self
                    .number("gain_at")
                    .map(f64::abs)
                    .filter(|amperes| amperes.is_finite() && *amperes > 0.0),
                ..Ranges::default()
            },
            "jfet_n" | "jfet_p" => {
                let (idss, cut_off) = (
                    range("idss_min", "idss_max")?,
                    range("vgs_off_min", "vgs_off_max")?,
                );
                Ranges {
                    idss: Some(idss),
                    cut_off: Some(cut_off),
                    ..Ranges::default()
                }
            }
            _ => return None,
        };
        (ranges.gain.is_some() || ranges.idss.is_some()).then_some(ranges)
    }

    /// What the record states of a capacitor or an inductor that a
    /// netlist writes beside its value; nothing for another kind, or
    /// for a record that states none of it.
    pub fn passive(&self) -> Option<Passive> {
        let stated = |name: &str| {
            self.number(name)
                .filter(|value| value.is_finite() && *value > 0.0)
        };
        let passive = match self.kind.as_str() {
            "capacitor" | "capacitor_polarized" => Passive {
                series: stated("esr"),
                across: stated("insulation").or_else(|| {
                    let (volts, amperes) = (stated("voltage")?, stated("leakage")?);
                    Some(volts / amperes)
                }),
            },
            "inductor" => Passive {
                series: stated("dcr"),
                across: None,
            },
            _ => return None,
        };
        (passive != Passive::default()).then_some(passive)
    }

    /// The record after a change.
    pub fn changed(&self, change: &Change) -> Self {
        let mut part = self.clone();
        for (field, new) in [
            (&mut part.kind, &change.kind),
            (&mut part.manufacturer, &change.manufacturer),
            (&mut part.number, &change.number),
            (&mut part.datasheet, &change.datasheet),
            (&mut part.model, &change.model),
            (&mut part.notes, &change.notes),
            (&mut part.source, &change.source),
        ] {
            if let Some(new) = new {
                field.clone_from(new);
            }
        }
        for name in &change.unset {
            part.params.remove(name);
            part.from.remove(name);
        }
        for (name, value) in &change.set {
            let value = value.trim().to_owned();
            // A value that changes is no longer the one somebody said
            // the source of.
            if part.params.get(name) != Some(&value) {
                part.from.remove(name);
            }
            part.params.insert(name.clone(), value);
        }
        for (name, from) in &change.from {
            part.from.insert(name.clone(), from.clone());
        }
        for name in &change.no_from {
            part.from.remove(name);
        }
        part.alternates.retain(|other| {
            !change
                .no_alternates
                .iter()
                .any(|gone| gone.eq_ignore_ascii_case(other))
        });
        for other in &change.alternates {
            if !part
                .alternates
                .iter()
                .any(|have| have.eq_ignore_ascii_case(other))
            {
                part.alternates.push(other.clone());
            }
        }
        part
    }

    /// One line for a list.
    pub fn line(&self) -> String {
        let mut line = format!("{} ({})", self.id, self.kind);
        let maker = match (self.manufacturer.as_str(), self.number.as_str()) {
            ("", "") => String::new(),
            ("" | "any", number) => number.to_owned(),
            (maker, "") => maker.to_owned(),
            (maker, number) if number.eq_ignore_ascii_case(&self.id) => maker.to_owned(),
            (maker, number) => format!("{maker} {number}"),
        };
        if !maker.is_empty() {
            line.push_str(": ");
            line.push_str(&maker);
        }
        let params: Vec<String> = self
            .params
            .iter()
            .map(|(name, value)| format!("{name} {value}"))
            .collect();
        if !params.is_empty() {
            line.push_str("; ");
            line.push_str(&params.join(", "));
        }
        if !self.model.is_empty() {
            line.push_str("; model ");
            line.push_str(&self.model);
        }
        line
    }

    /// Everything known of it, a line for each thing.
    pub fn text(&self) -> String {
        let mut text = format!("{} ({})\n", self.id, self.kind);
        let mut say = |what: &str, value: &str| {
            if !value.is_empty() {
                text.push_str(&format!("  {what}: {value}\n"));
            }
        };
        say("manufacturer", &self.manufacturer);
        say("number", &self.number);
        for (name, value) in &self.params {
            match self.from.get(name) {
                Some(from) => say(name, &format!("{value} ({})", from.said())),
                None => say(name, value),
            }
        }
        say("model", &self.model);
        say("datasheet", &self.datasheet);
        say("alternates", &self.alternates.join(", "));
        say("notes", &self.notes);
        say("source", &self.source);
        say("added", &self.added);
        if let Some(live) = &self.live {
            say("live figures", &live.figures());
            say("  got", &live.from());
            say("  note", &live.note);
        }
        text
    }
}

/// A change to a record: what is given replaces what was there.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Change {
    pub kind: Option<String>,
    pub manufacturer: Option<String>,
    pub number: Option<String>,
    pub datasheet: Option<String>,
    pub model: Option<String>,
    pub notes: Option<String>,
    pub source: Option<String>,
    /// Parameters to give a value.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub set: BTreeMap<String, String>,
    /// Parameters to take away.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unset: Vec<String>,
    /// Parts that can stand in for it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alternates: Vec<String>,
    /// Parts that cannot after all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub no_alternates: Vec<String>,
    /// Whose a parameter's value is, by its name: of one being set, or
    /// of one that is there.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub from: BTreeMap<String, FigureFrom>,
    /// Parameters to say nothing of whose they are any more.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub no_from: Vec<String>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// How a parameter is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Is {
    #[serde(rename = ">=")]
    AtLeast,
    #[serde(rename = "<=")]
    AtMost,
    #[serde(rename = ">")]
    Above,
    #[serde(rename = "<")]
    Below,
    #[serde(rename = "=")]
    Equal,
    #[serde(rename = "!=")]
    Not,
}

impl Is {
    fn sign(self) -> &'static str {
        match self {
            Self::AtLeast => ">=",
            Self::AtMost => "<=",
            Self::Above => ">",
            Self::Below => "<",
            Self::Equal => "=",
            Self::Not => "!=",
        }
    }
}

/// One thing asked of a parameter: `voltage>=400`, `dielectric=C0G`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Condition {
    pub name: String,
    pub is: Is,
    pub value: String,
}

impl Condition {
    /// Reads `name>=value`, with `>=`, `<=`, `>`, `<`, `=` or `!=`.
    pub fn parse(text: &str) -> Result<Self, String> {
        const SIGNS: [(&str, Is); 6] = [
            (">=", Is::AtLeast),
            ("<=", Is::AtMost),
            ("!=", Is::Not),
            (">", Is::Above),
            ("<", Is::Below),
            ("=", Is::Equal),
        ];
        let found = SIGNS
            .iter()
            .filter_map(|&(sign, is)| text.find(sign).map(|at| (at, sign, is)))
            .min_by_key(|&(at, sign, _)| (at, std::cmp::Reverse(sign.len())));
        let wrong = || {
            format!(
                "`{}` is not a condition: write a parameter, one of >= <= > < = !=, and a \
                 value, as in voltage>=400 or dielectric=C0G",
                text.replace(|c: char| c.is_control(), " ")
            )
        };
        let (at, sign, is) = found.ok_or_else(wrong)?;
        let name = text[..at].trim();
        let value = text[at + sign.len()..].trim();
        let plain = name.starts_with(|c: char| c.is_ascii_lowercase())
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !plain || value.is_empty() || value.chars().any(char::is_control) {
            return Err(wrong());
        }
        Ok(Self {
            name: name.to_owned(),
            is,
            value: value.to_owned(),
        })
    }

    /// Whether a part meets it. One that does not have the parameter, or
    /// has it in words where a number is asked, does not.
    pub fn met_by(&self, part: &Part) -> bool {
        let Some(has) = part.params.get(&self.name) else {
            return false;
        };
        let numbers =
            number(&part.kind, &self.name, has).zip(number(&part.kind, &self.name, &self.value));
        match (self.is, numbers) {
            (Is::AtLeast, Some((has, asked))) => has >= asked,
            (Is::AtMost, Some((has, asked))) => has <= asked,
            (Is::Above, Some((has, asked))) => has > asked,
            (Is::Below, Some((has, asked))) => has < asked,
            (Is::Equal, Some((has, asked))) => same(has, asked),
            (Is::Not, Some((has, asked))) => !same(has, asked),
            (Is::Equal, None) => has.trim().eq_ignore_ascii_case(self.value.trim()),
            (Is::Not, None) => !has.trim().eq_ignore_ascii_case(self.value.trim()),
            (_, None) => false,
        }
    }
}

/// Whether two numbers read from text are the same number.
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
}

impl TryFrom<String> for Condition {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text)
    }
}

impl From<Condition> for String {
    fn from(condition: Condition) -> Self {
        format!(
            "{}{}{}",
            condition.name,
            condition.is.sign(),
            condition.value
        )
    }
}

/// What a search asks. Everything given must hold.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Query {
    /// Words, each of which must be in the id, the number, the maker,
    /// the model, the notes or an alternate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// What its parameters must be.
    #[serde(rename = "where", skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    /// A value it must be made in: `4.7k`, `100n`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The model that simulates it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Query {
    /// What cannot be asked, in words.
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        if let Some(kind) = &self.kind
            && kind_named(kind).is_none()
            && !CATALOGUE_ONLY.contains(&kind.as_str())
        {
            found.push(match closest_kind(kind) {
                Some(close) => {
                    format!("`{kind}` is not a kind of component; did you mean `{close}`?")
                }
                None => format!("`{kind}` is not a kind of component; see `daudio circuit kinds`"),
            });
        }
        let units = [Unit::Ohm, Unit::Farad, Unit::Henry];
        if let Some(value) = &self.value {
            let reads = match self.kind.as_deref().map(value_unit) {
                Some(Some(unit)) => parse_quantity(value, unit).is_some(),
                Some(None) => false,
                None => units
                    .iter()
                    .any(|&unit| parse_quantity(value, unit).is_some()),
            };
            if !reads {
                found.push(format!(
                    "`{value}` is not a value a part is made in: write it as on a schematic \
                     (4.7k, 100n), for a resistor, a potentiometer, a capacitor or an inductor"
                ));
            }
        }
        for condition in &self.conditions {
            let Some(param) = param_named(&condition.name) else {
                continue;
            };
            let ordered = !matches!(condition.is, Is::Equal | Is::Not);
            let reads = match param.measure {
                Measure::Text => !ordered,
                Measure::Value => match self.kind.as_deref().map(value_unit) {
                    Some(Some(unit)) => parse_quantity(&condition.value, unit).is_some(),
                    Some(None) => false,
                    None => units
                        .iter()
                        .any(|&unit| parse_quantity(&condition.value, unit).is_some()),
                },
                _ => number("", &condition.name, &condition.value).is_some(),
            };
            if reads {
                continue;
            }
            found.push(match param.measure {
                Measure::Text => format!(
                    "{} is words, and can only be asked with = or !=",
                    condition.name
                ),
                Measure::Percent => format!(
                    "{} is a percentage: write {0}{}1%, not `{}`",
                    condition.name,
                    condition.is.sign(),
                    condition.value
                ),
                Measure::Of(unit) => format!(
                    "{} is a {}, such as {}; `{}` is not one",
                    condition.name,
                    unit.quantity(),
                    unit.examples(),
                    condition.value
                ),
                Measure::Value | Measure::Number => format!(
                    "{} is a number or a value; `{}` is not one",
                    condition.name, condition.value
                ),
            });
        }
        found
    }

    /// Whether a part is what is asked for.
    pub fn finds(&self, part: &Part) -> bool {
        if let Some(kind) = &self.kind
            && &part.kind != kind
        {
            return false;
        }
        if let Some(model) = &self.model
            && !part.model.eq_ignore_ascii_case(model)
        {
            return false;
        }
        if let Some(text) = &self.text {
            let mut hay = [
                part.id.as_str(),
                &part.number,
                &part.manufacturer,
                &part.model,
                &part.notes,
                &part.kind,
            ]
            .join("\n");
            for other in &part.alternates {
                hay.push('\n');
                hay.push_str(other);
            }
            let hay = hay.to_lowercase();
            if !text
                .split_whitespace()
                .all(|word| hay.contains(&word.to_lowercase()))
            {
                return false;
            }
        }
        if let Some(value) = &self.value {
            let Some(asked) = value_unit(&part.kind).and_then(|unit| parse_quantity(value, unit))
            else {
                return false;
            };
            let (Some(least), Some(most)) = (part.number("value_min"), part.number("value_max"))
            else {
                return false;
            };
            // A hair of room, so that 4.7k is within 4.7k to 10M.
            if asked < least * (1.0 - 1e-9) || asked > most * (1.0 + 1e-9) {
                return false;
            }
        }
        self.conditions
            .iter()
            .all(|condition| condition.met_by(part))
    }
}

/// Lower case, as ids are compared.
pub fn key(id: &str) -> String {
    id.to_ascii_lowercase()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seed {
    format: u32,
    source: String,
    added: String,
    parts: Vec<Part>,
}

/// What the seed has that a catalogue has not, for one part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gain {
    pub id: String,
    /// The whole record, where the catalogue has no part of this id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<Part>,
    /// The parameters the seed states and the catalogue's record lacks.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
    /// Whose a parameter's value is, where the seed says and the
    /// catalogue's record does not: of the parameters above, and of
    /// those the record has with the seed's own value.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub from: BTreeMap<String, FigureFrom>,
}

impl Gain {
    /// In a line.
    pub fn said(&self) -> String {
        match &self.record {
            Some(part) => format!("{}: a new record, {}", self.id, part.kind),
            None => {
                let mut said: Vec<String> = self
                    .params
                    .iter()
                    .map(|(name, value)| format!("{name}={value}"))
                    .collect();
                let whose: Vec<&str> = self
                    .from
                    .keys()
                    .filter(|name| !self.params.contains_key(*name))
                    .map(String::as_str)
                    .collect();
                if !whose.is_empty() {
                    said.push(format!(
                        "whose the value is, and of what day, for {}",
                        whose.join(" ")
                    ));
                }
                format!("{}: {}", self.id, said.join(", "))
            }
        }
    }
}

/// What the seed of this build has that `have` has not: the records of
/// ids it lacks, and for a record it has, the parameters it lacks. A
/// value that is there is never part of it, whatever the seed says: the
/// catalogue is its owner's.
pub fn seed_gain(have: &[Part]) -> Vec<Gain> {
    seed()
        .into_iter()
        .filter_map(|part| {
            let Some(had) = have.iter().find(|had| key(&had.id) == key(&part.id)) else {
                return Some(Gain {
                    id: part.id.clone(),
                    record: Some(part),
                    params: BTreeMap::new(),
                    from: BTreeMap::new(),
                });
            };
            // Whose a value is goes with a value the catalogue lacks,
            // or has as the seed has it: never with one that is other.
            let from: BTreeMap<String, FigureFrom> = part
                .from
                .iter()
                .filter(|(name, _)| !had.from.contains_key(*name))
                .filter(
                    |(name, _)| match (had.params.get(*name), part.params.get(*name)) {
                        (None, _) => true,
                        (Some(have), Some(seed)) => same_value(&part.kind, name, have, seed),
                        (Some(_), None) => false,
                    },
                )
                .map(|(name, from)| (name.clone(), from.clone()))
                .collect();
            let params: BTreeMap<String, String> = part
                .params
                .into_iter()
                .filter(|(name, _)| !had.params.contains_key(name))
                .collect();
            (!params.is_empty() || !from.is_empty()).then(|| Gain {
                id: had.id.clone(),
                record: None,
                params,
                from,
            })
        })
        .collect()
}

/// Whether two values of a parameter are one: as numbers where both
/// are, so that `3M` and `3000k` are the same.
fn same_value(kind: &str, name: &str, one: &str, other: &str) -> bool {
    match (number(kind, name, one), number(kind, name, other)) {
        (Some(one), Some(other)) => one == other,
        _ => one.trim() == other.trim(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeedWas {
    format: u32,
    #[allow(dead_code)]
    about: String,
    was: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

/// The fields of a record, besides its parameters, that the seed's may
/// differ in and that can be taken from it.
pub const SEED_FIELDS: [&str; 4] = ["manufacturer", "model", "datasheet", "notes"];

/// One thing a catalogue's record says otherwise than the seed's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Differing {
    /// A parameter's name, or one of [`SEED_FIELDS`].
    pub name: String,
    /// What the catalogue's record says; nothing where it says none.
    pub have: String,
    /// What the seed says.
    pub seed: String,
    /// Whether the catalogue's is what the seed of an earlier build
    /// said: then it was the seed's and nobody set it. Where it is
    /// not, somebody did, or it came from elsewhere.
    pub was_the_seeds: bool,
}

impl Differing {
    /// In words.
    pub fn said(&self) -> String {
        let whose = if self.was_the_seeds {
            "what the seed said before: nobody set it here"
        } else if self.have.is_empty() {
            "none here"
        } else {
            "not what the seed ever said: set here, or from elsewhere"
        };
        if self.name == "notes" {
            return format!("notes: the seed's are other ({whose})");
        }
        if self.have.is_empty() {
            return format!("{}: none here, {} in the seed", self.name, self.seed);
        }
        format!(
            "{}: {} here, {} in the seed ({whose})",
            self.name, self.have, self.seed
        )
    }
}

/// Where a catalogue's record says otherwise than the seed's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Differs {
    pub id: String,
    pub figures: Vec<Differing>,
}

/// A field of a record by its name, of [`SEED_FIELDS`].
fn field<'a>(part: &'a Part, name: &str) -> &'a str {
    match name {
        "manufacturer" => &part.manufacturer,
        "model" => &part.model,
        "datasheet" => &part.datasheet,
        _ => &part.notes,
    }
}

/// Where the records of `have` say otherwise than the seed of this
/// build, part by part: a parameter both state with another value (as
/// numbers where both are, so that `3M` and `3000k` are the same), and
/// the maker, the model, the datasheet and the notes. Each with whether
/// the catalogue's value is what an earlier seed said. What the seed
/// has and the catalogue lacks altogether is [`seed_gain`]'s, not
/// this. Nothing is changed by asking.
pub fn seed_differs(have: &[Part]) -> Vec<Differs> {
    let was: SeedWas = serde_json::from_str(SEED_WAS).expect("the seed's earlier values read");
    assert_eq!(
        was.format, 1,
        "the seed's earlier values are in a format this build reads"
    );
    seed()
        .into_iter()
        .filter_map(|part| {
            let had = have.iter().find(|had| key(&had.id) == key(&part.id))?;
            let earlier = was.was.get(&part.id);
            let same =
                |name: &str, one: &str, other: &str| same_value(&part.kind, name, one, other);
            let was_the_seeds = |name: &str, value: &str| {
                earlier
                    .and_then(|earlier| earlier.get(name))
                    .is_some_and(|values| values.iter().any(|one| same(name, one, value)))
            };
            let mut figures: Vec<Differing> = part
                .params
                .iter()
                .filter_map(|(name, seed)| {
                    let have = had.params.get(name)?;
                    (!same(name, have, seed)).then(|| Differing {
                        name: name.clone(),
                        have: have.clone(),
                        seed: seed.clone(),
                        was_the_seeds: was_the_seeds(name, have),
                    })
                })
                .collect();
            for name in SEED_FIELDS {
                let (have, seed) = (field(had, name), field(&part, name));
                if !seed.is_empty() && have.trim() != seed.trim() {
                    figures.push(Differing {
                        name: name.to_owned(),
                        have: have.to_owned(),
                        seed: seed.to_owned(),
                        was_the_seeds: !have.is_empty() && was_the_seeds(name, have),
                    });
                }
            }
            (!figures.is_empty()).then(|| Differs {
                id: had.id.clone(),
                figures,
            })
        })
        .collect()
}

/// A record with the seed's value in place of its own for each of the
/// named things that differ, and what was changed. With no name, all
/// that differ. A name that does not differ is a mistake, and so is a
/// part the seed has not or that differs in nothing.
pub fn seed_taken(had: &Part, names: &[String]) -> Result<(Part, Vec<Differing>), Vec<String>> {
    let Some(differs) = seed_differs(core::slice::from_ref(had)).into_iter().next() else {
        return Err(vec![
            if seed().iter().any(|part| key(&part.id) == key(&had.id)) {
                format!(
                    "{} says nothing otherwise than the seed: there is nothing to take",
                    had.id
                )
            } else {
                format!("{} is not a part of the seed", had.id)
            },
        ]);
    };
    let problems: Vec<String> = names
        .iter()
        .filter(|name| !differs.figures.iter().any(|one| &one.name == *name))
        .map(|name| {
            format!(
                "{} does not differ from the seed in `{name}`; it differs in: {}",
                had.id,
                differs
                    .figures
                    .iter()
                    .map(|one| one.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect();
    if !problems.is_empty() {
        return Err(problems);
    }
    let of_seed = seed()
        .into_iter()
        .find(|part| key(&part.id) == key(&had.id))
        .unwrap_or_default();
    let mut part = had.clone();
    let mut taken = Vec::new();
    for one in differs.figures {
        if !names.is_empty() && !names.contains(&one.name) {
            continue;
        }
        match one.name.as_str() {
            "manufacturer" => part.manufacturer.clone_from(&one.seed),
            "model" => part.model.clone_from(&one.seed),
            "datasheet" => part.datasheet.clone_from(&one.seed),
            "notes" => part.notes.clone_from(&one.seed),
            name => {
                part.params.insert(name.to_owned(), one.seed.clone());
                // Whose it is goes with the value: the seed's, or
                // nothing where the seed does not say.
                match of_seed.from.get(name) {
                    Some(from) => part.from.insert(name.to_owned(), from.clone()),
                    None => part.from.remove(name),
                };
            }
        }
        taken.push(one);
    }
    Ok((part, taken))
}

/// The parts that come with the app, by id: resistor and capacitor
/// series, common small-signal transistors, JFETs, op-amps, diodes,
/// tubes and potentiometers. Each says it is from the seed. A part that
/// names another as its alternate is that one's too.
pub fn seed() -> Vec<Part> {
    let seed: Seed = serde_json::from_str(SEED).expect("the seed of parts reads");
    assert_eq!(
        seed.format, 1,
        "the seed of parts is in a format this build reads"
    );
    let mut parts = seed.parts;
    let pairs: Vec<(String, String)> = parts
        .iter()
        .flat_map(|part| {
            part.alternates
                .iter()
                .map(|other| (part.id.clone(), other.clone()))
        })
        .collect();
    for part in &mut parts {
        part.source.clone_from(&seed.source);
        part.added.clone_from(&seed.added);
        for (one, other) in &pairs {
            if other == &part.id && !part.alternates.contains(one) {
                part.alternates.push(one.clone());
            }
        }
        part.alternates.sort_by_key(|id| key(id));
    }
    parts.sort_by_key(|part| key(&part.id));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Library;

    fn part(id: &str, kind: &str, params: &[(&str, &str)]) -> Part {
        Part {
            id: id.to_owned(),
            kind: kind.to_owned(),
            params: params
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            ..Part::default()
        }
    }

    #[test]
    fn the_seed_is_sound_and_holds_what_a_builder_reaches_for() {
        let parts = seed();
        assert!(parts.len() >= 60, "{}", parts.len());
        let library = Library::generic();
        let ids: Vec<String> = parts.iter().map(|part| key(&part.id)).collect();
        for part in &parts {
            assert_eq!(part.problems(), Vec::<String>::new(), "{}", part.id);
            assert_eq!(part.source, "the seed that comes with dreamer-audio");
            assert_eq!(part.added.len(), 10, "{}", part.id);
            // The model it names is one that comes with the app.
            if !part.model.is_empty() {
                assert!(
                    library.get(&part.model).is_some(),
                    "{}: {}",
                    part.id,
                    part.model
                );
            }
            // Its alternates are parts of the seed, of its own kind, and
            // it is theirs.
            for other in &part.alternates {
                let other = parts
                    .iter()
                    .find(|part| &part.id == other)
                    .unwrap_or_else(|| panic!("{}: {other}", part.id));
                assert_eq!(other.kind, part.kind, "{} and {}", part.id, other.id);
                assert!(
                    other.alternates.contains(&part.id),
                    "{} and {}",
                    other.id,
                    part.id
                );
            }
        }
        // No two ids differ only by case.
        let mut once = ids.clone();
        once.sort();
        once.dedup();
        assert_eq!(once.len(), ids.len());
        // In order.
        assert_eq!(ids, once);
        // Something of each kind the issue names.
        for kind in [
            "resistor",
            "capacitor",
            "capacitor_polarized",
            "potentiometer",
            "npn",
            "pnp",
            "jfet_n",
            "opamp",
            "diode",
            "zener",
            "led",
            "triode",
            "pentode",
            "rectifier_tube",
        ] {
            assert!(parts.iter().any(|part| part.kind == kind), "{kind}");
        }
        let tapers: Vec<&str> = parts
            .iter()
            .filter(|part| part.kind == "potentiometer")
            .map(|part| part.params["taper"].as_str())
            .collect();
        assert_eq!(tapers, ["A", "B", "C"]);
        // The same every time.
        assert_eq!(seed(), parts);
    }

    #[test]
    fn a_search_asks_by_kind_and_by_ranges_of_parameters() {
        let parts = seed();
        let found = |query: Query| -> Vec<String> {
            assert_eq!(query.problems(), Vec::<String>::new());
            parts
                .iter()
                .filter(|part| query.finds(part))
                .map(|part| part.id.clone())
                .collect()
        };
        let conditions = |texts: &[&str]| -> Vec<Condition> {
            texts
                .iter()
                .map(|text| Condition::parse(text).unwrap())
                .collect()
        };
        // Film capacitors good for a tube amplifier's plate.
        assert_eq!(
            found(Query {
                kind: Some("capacitor".to_owned()),
                conditions: conditions(&["voltage>=400"]),
                ..Query::default()
            }),
            ["C-FILM-400V", "C-PP-630V"]
        );
        // Resistors of a watt or more, and of one percent.
        assert_eq!(
            found(Query {
                kind: Some("resistor".to_owned()),
                conditions: conditions(&["power >= 1"]),
                ..Query::default()
            }),
            ["R-MOX-1W-5", "R-MOX-2W-5", "R-WW-5W-5"]
        );
        assert_eq!(
            found(Query {
                kind: Some("resistor".to_owned()),
                conditions: conditions(&["tolerance<=1%", "power>250m"]),
                ..Query::default()
            }),
            ["R-MF-0.6W-1"]
        );
        // Written with a prefix or without, it is the same number.
        assert_eq!(
            found(Query {
                kind: Some("npn".to_owned()),
                conditions: conditions(&["gain_min>=400", "voltage<30"]),
                ..Query::default()
            }),
            ["2N5089"]
        );
        // Words are compared whole, whatever their case.
        assert_eq!(
            found(Query {
                conditions: conditions(&["dielectric=c0g"]),
                ..Query::default()
            }),
            ["C-C0G-50V"]
        );
        assert_eq!(
            found(Query {
                kind: Some("npn".to_owned()),
                conditions: conditions(&["pinout!=EBC", "voltage=45"]),
                ..Query::default()
            }),
            ["BC547B", "BC550C"]
        );
        // A value a part is made in, in the unit of its kind.
        assert_eq!(
            found(Query {
                value: Some("220u".to_owned()),
                conditions: conditions(&["voltage>=50"]),
                ..Query::default()
            }),
            ["C-EL-450V", "C-EL-50V", "C-EL-63V"]
        );
        assert_eq!(
            found(Query {
                kind: Some("resistor".to_owned()),
                value: Some("4k7".to_owned()),
                conditions: conditions(&["power>=2"]),
                ..Query::default()
            }),
            ["R-MOX-2W-5", "R-WW-5W-5"]
        );
        // By number, by maker, by what it is like, by its model.
        assert_eq!(
            found(Query {
                text: Some("tl07".to_owned()),
                ..Query::default()
            }),
            ["NE5532", "NJM4558", "OPA2134", "TL071", "TL072"]
        );
        assert_eq!(
            found(Query {
                text: Some("TL072CP".to_owned()),
                ..Query::default()
            }),
            ["TL072"]
        );
        assert_eq!(
            found(Query {
                text: Some("texas jfet".to_owned()),
                kind: Some("opamp".to_owned()),
                ..Query::default()
            }),
            ["OPA2134", "TL071", "TL072"]
        );
        assert_eq!(
            found(Query {
                model: Some("qn_small".to_owned()),
                ..Query::default()
            }),
            ["2N5088", "2N5089", "BC549C", "BC550C"]
        );
        // A part without the parameter is not found by it.
        assert!(
            found(Query {
                kind: Some("triode".to_owned()),
                conditions: conditions(&["current>=1"]),
                ..Query::default()
            })
            .is_empty()
        );
    }

    #[test]
    fn what_cannot_be_asked_is_said() {
        for (text, why) in [
            (
                "voltage",
                "`voltage` is not a condition: write a parameter, one of",
            ),
            ("=5", "`=5` is not a condition"),
            ("voltage>=", "`voltage>=` is not a condition"),
            ("Voltage>=5", "`Voltage>=5` is not a condition"),
        ] {
            let refused = Condition::parse(text).unwrap_err();
            assert!(refused.starts_with(why), "{refused}");
        }
        let read = Condition::parse("vgs_off_min >= -1.5").unwrap();
        assert_eq!(
            (read.name.as_str(), read.is, read.value.as_str()),
            ("vgs_off_min", Is::AtLeast, "-1.5")
        );
        assert_eq!(String::from(read), "vgs_off_min>=-1.5");

        let asked = |kind: Option<&str>, value: Option<&str>, conditions: &[&str]| Query {
            kind: kind.map(str::to_owned),
            value: value.map(str::to_owned),
            conditions: conditions
                .iter()
                .map(|text| Condition::parse(text).unwrap())
                .collect(),
            ..Query::default()
        };
        assert_eq!(
            asked(Some("resistr"), None, &[]).problems(),
            ["`resistr` is not a kind of component; did you mean `resistor`?"]
        );
        assert_eq!(
            asked(None, None, &["voltage>=lots"]).problems(),
            ["voltage is a voltage, such as 9, -15 or 470; `lots` is not one"]
        );
        assert_eq!(
            asked(None, None, &["package>DIP"]).problems(),
            ["package is words, and can only be asked with = or !="]
        );
        assert_eq!(
            asked(None, None, &["tolerance<=1"]).problems(),
            ["tolerance is a percentage: write tolerance<=1%, not `1`"]
        );
        assert_eq!(asked(Some("npn"), Some("4.7k"), &[]).problems().len(), 1);
        assert!(asked(None, Some("soon"), &[]).problems()[0].starts_with("`soon` is not a value"));
        // A parameter the catalogue has no meaning for is asked as it is.
        assert!(
            asked(None, None, &["colour=red", "length>=3"])
                .problems()
                .is_empty()
        );
    }

    #[test]
    fn a_record_that_cannot_be_kept_says_why() {
        let sound = part(
            "BC337-40",
            "npn",
            &[
                ("voltage", "45"),
                ("gain_min", "250"),
                ("gain_max", "630"),
                ("colour", "black"),
            ],
        );
        assert_eq!(sound.problems(), Vec::<String>::new());
        assert_eq!(sound.number("voltage"), Some(45.0));
        assert_eq!(sound.number("colour"), None);

        let said = |part: Part| part.problems().join("; ");
        assert!(said(part("../x", "npn", &[])).starts_with("`../x` is not a part's id"));
        assert!(said(part("", "npn", &[])).starts_with("a part's id is empty"));
        assert_eq!(
            said(part("X", "transistor", &[])),
            "`transistor` is not a kind of component; see `daudio circuit kinds`"
        );
        assert_eq!(
            said(part("X", "capacitr", &[])),
            "`capacitr` is not a kind of component; did you mean `capacitor`?"
        );
        assert_eq!(
            said(part("X", "capacitor", &[("voltage", "high")])),
            "voltage is a voltage, such as 9, -15 or 470; `high` is not one"
        );
        assert_eq!(
            said(part("X", "resistor", &[("tolerance", "1")])),
            "tolerance is a percentage, such as 1% or 20%; `1` is not one"
        );
        assert_eq!(
            said(part("X", "capacitor", &[("value_min", "4R7")])),
            "value_min is a capacitance, such as 22n, 4.7u or 100p; `4R7` is not one"
        );
        assert_eq!(
            said(part("X", "npn", &[("value_min", "1k")])),
            "value_min is for a part with a value (a resistor, a capacitor, an inductor), and \
             this is an NPN transistor"
        );
        assert_eq!(
            said(part(
                "X",
                "npn",
                &[("gain_min", "400"), ("gain_max", "100")]
            )),
            "gain_min (400) is above gain_max (100)"
        );
        assert_eq!(
            said(part("X", "npn", &[("Gain", "400")])),
            "`Gain` is not a parameter's name: use small letters, digits and `_`, beginning \
             with a letter"
        );
        assert_eq!(
            said(part("X", "npn", &[("package", " ")])),
            "package has no value"
        );
        for address in [
            "file:///etc/passwd",
            "https://",
            "https://a b",
            "javascript:x",
        ] {
            let with = Part {
                datasheet: address.to_owned(),
                ..part("X", "npn", &[])
            };
            assert_eq!(
                said(with),
                "the datasheet is an address that begins http:// or https://, with no spaces",
                "{address}"
            );
        }
        let with = Part {
            notes: "one\ntwo".to_owned(),
            model: "/tmp/x".to_owned(),
            alternates: vec!["x".to_owned(), "Y".to_owned(), "y".to_owned()],
            ..part("X", "npn", &[])
        };
        let found = with.problems();
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found[0].starts_with("the notes is one line of text"));
        assert!(found[1].contains("is not a name for a model"));
        assert_eq!(found[2], "a part is not an alternate of itself");
        assert_eq!(found[3], "y is given as an alternate twice");
    }

    #[test]
    fn a_change_replaces_only_what_it_gives() {
        let had = Part {
            notes: "as bought".to_owned(),
            alternates: vec!["A".to_owned(), "B".to_owned()],
            ..part("X", "npn", &[("voltage", "45"), ("package", "TO-92")])
        };
        assert_eq!(had.changed(&Change::default()), had);
        assert!(Change::default().is_empty());
        let change = Change {
            notes: Some(String::new()),
            model: Some("QN_GP".to_owned()),
            set: [("voltage".to_owned(), " 60 ".to_owned())].into(),
            unset: vec!["package".to_owned(), "absent".to_owned()],
            alternates: vec!["C".to_owned(), "a".to_owned()],
            no_alternates: vec!["b".to_owned()],
            ..Change::default()
        };
        let now = had.changed(&change);
        assert_eq!(now.notes, "");
        assert_eq!(now.model, "QN_GP");
        assert_eq!(now.params, [("voltage".to_owned(), "60".to_owned())].into());
        assert_eq!(now.alternates, ["A", "C"]);
        assert_eq!(now.kind, "npn");
    }

    #[test]
    fn a_part_is_said_in_a_line_and_in_full() {
        let parts = seed();
        let get = |id: &str| parts.iter().find(|part| part.id == id).unwrap();
        assert_eq!(
            get("TL072").line(),
            "TL072 (opamp): Texas Instruments TL072CP; aol 106, channels 2, gbw 5.25M, ib 65p, \
             package DIP-8, rin 1000G, rout 125, slew 20, supply_max 42, swing 1.5; model \
             OPAMP_JFET"
        );
        assert_eq!(
            get("C-PP-630V").line(),
            "C-PP-630V (capacitor): polypropylene film capacitor; dielectric polypropylene, \
             package radial or axial, tolerance 5%, value_max 470n, value_min 1n, voltage 630"
        );
        assert_eq!(
            get("2N5088").text(),
            "2N5088 (npn)\n  manufacturer: onsemi\n  number: 2N5088\n  current: 100m (its sheet's, read 2027-01-02)\n  \
             gain_at: 100u (its sheet's, read 2027-01-02)\n  gain_max: 900 (its sheet's, most, at 100 µA, \
             read 2027-01-02)\n  gain_min: 300 (its sheet's, least, at 100 µA, read \
             2027-01-02)\n  package: TO-92\n  pinout: EBC\n  power: 625m (its sheet's, read 2027-01-02)\n  \
             rth_ja: 200 (its sheet's, read 2027-01-02)\n  rth_jc: 83.3 (its sheet's, read 2027-01-02)\n  tj_max: 150 (its sheet's, read 2027-01-02)\n  \
             voltage: 30 (its sheet's, read 2027-01-02)\n  model: QN_SMALL\n  datasheet: \
             https://www.onsemi.com/pdf/datasheet/2n5088-d.pdf\n  alternates: 2N5089, BC549C\n  \
             notes: Its figures are those of its maker's sheet, read on 2027-01-02. The gain is \
             at 100 µA and 5 V; at 1 mA the sheet states at least 350.\n  source: the seed that \
             comes with dreamer-audio\n  added: 2026-12-25\n"
        );
    }

    /// A catalogue made from an earlier seed is told where it says
    /// otherwise than this one, with whether each value was the
    /// seed's or somebody's; nothing is taken but what is named.
    #[test]
    fn where_a_catalogue_differs_from_the_seed_is_said_and_taken_by_name() {
        let seed = seed();
        assert_eq!(seed_differs(&seed), []);
        let mut have = seed.clone();
        let tl072 = have.iter_mut().find(|part| part.id == "TL072").unwrap();
        // As the seed had it before its figures were its maker's
        // sheet's, but for a slew rate somebody set, and the same
        // supply written another way.
        tl072.params.insert("gbw".to_owned(), "3000k".to_owned());
        tl072.params.insert("slew".to_owned(), "16".to_owned());
        tl072
            .params
            .insert("supply_max".to_owned(), "42.0".to_owned());
        tl072.params.remove("aol");
        tl072.datasheet.clear();
        "A dual op-amp.".clone_into(&mut tl072.notes);
        let differs = seed_differs(&have);
        assert_eq!(differs.len(), 1);
        let said: Vec<String> = differs[0].figures.iter().map(Differing::said).collect();
        assert_eq!(
            said,
            [
                "gbw: 3000k here, 5.25M in the seed (what the seed said before: nobody set it \
                 here)",
                "slew: 16 here, 20 in the seed (not what the seed ever said: set here, or from \
                 elsewhere)",
                "datasheet: none here, https://www.ti.com/lit/ds/symlink/tl072.pdf in the seed",
                "notes: the seed's are other (not what the seed ever said: set here, or from \
                 elsewhere)",
            ]
        );
        // What it lacks is the other list's.
        assert!(seed_gain(&have).iter().any(|gain| gain.id == "TL072"
            && gain.params.keys().map(String::as_str).collect::<Vec<_>>() == ["aol"]));
        // One by name: nothing else moves.
        let had = have.iter().find(|part| part.id == "TL072").unwrap().clone();
        let (part, taken) = seed_taken(&had, &["gbw".to_owned()]).unwrap();
        assert_eq!(taken.len(), 1);
        assert_eq!(part.params["gbw"], "5.25M");
        assert_eq!(
            (part.params["slew"].as_str(), part.datasheet.as_str()),
            ("16", "")
        );
        assert!(!part.params.contains_key("aol"));
        // All of them.
        let (part, taken) = seed_taken(&had, &[]).unwrap();
        assert_eq!(taken.len(), 4);
        assert_eq!(seed_differs(&[part]), []);
        // What does not differ, and what is not the seed's.
        assert_eq!(
            seed_taken(&had, &["supply_max".to_owned()]).unwrap_err(),
            [
                "TL072 does not differ from the seed in `supply_max`; it differs in: gbw, slew, \
              datasheet, notes"
            ]
        );
        let whole = seed.iter().find(|part| part.id == "TL072").unwrap();
        assert_eq!(
            seed_taken(whole, &[]).unwrap_err(),
            ["TL072 says nothing otherwise than the seed: there is nothing to take"]
        );
        let mut mine = whole.clone();
        "MY-PART".clone_into(&mut mine.id);
        assert_eq!(
            seed_taken(&mine, &[]).unwrap_err(),
            ["MY-PART is not a part of the seed"]
        );
        // Every earlier value named is of a part and a thing the seed
        // still has, and is not what it says now.
        let was: SeedWas = serde_json::from_str(SEED_WAS).unwrap();
        for (id, things) in &was.was {
            let part = seed.iter().find(|part| &part.id == id).unwrap();
            for (name, values) in things {
                let now = if SEED_FIELDS.contains(&name.as_str()) {
                    field(part, name)
                } else {
                    part.params[name].as_str()
                };
                assert!(!values.iter().any(|value| value == now), "{id} {name}");
            }
        }
    }

    /// Whose a figure is is kept beside it, said with it, dropped when
    /// the value is changed without saying whose the new one is, and
    /// refused where it is not one of the ways a figure is got.
    #[test]
    fn whose_a_figure_is_is_kept_said_and_dropped_with_a_value_that_changes() {
        let sheet = |at: &str, point: &str| FigureFrom {
            whose: "sheet".to_owned(),
            day: "2027-01-02".to_owned(),
            at: at.to_owned(),
            point: point.to_owned(),
            ..FigureFrom::default()
        };
        let had = part("T1", "npn", &[("gain_min", "300"), ("voltage", "30")]);
        let change = Change {
            set: BTreeMap::from([("gain_max".to_owned(), "900".to_owned())]),
            from: BTreeMap::from([
                ("gain_max".to_owned(), sheet("100 µA, 5 V", "most")),
                ("gain_min".to_owned(), sheet("100 µA, 5 V", "least")),
            ]),
            ..Change::default()
        };
        let now = had.changed(&change);
        assert_eq!(now.problems(), Vec::<String>::new());
        assert!(
            now.text().contains(
                "  gain_max: 900 (its sheet's, most, at 100 µA, 5 V, read 2027-01-02)\n  \
                 gain_min: 300 (its sheet's, least, at 100 µA, 5 V, read 2027-01-02)\n  \
                 voltage: 30\n"
            ),
            "{}",
            now.text()
        );
        assert_eq!(
            FigureFrom {
                whose: "measured".to_owned(),
                day: "2027-01-02".to_owned(),
                ..FigureFrom::default()
            }
            .said(),
            "measured on the part, on 2027-01-02"
        );
        // The same value again keeps it; another value does not.
        let set = |value: &str| Change {
            set: BTreeMap::from([("gain_min".to_owned(), value.to_owned())]),
            ..Change::default()
        };
        assert!(now.changed(&set("300")).from.contains_key("gain_min"));
        let other = now.changed(&set("250"));
        assert!(!other.from.contains_key("gain_min") && other.from.contains_key("gain_max"));
        // Taken away with its parameter, or alone.
        let gone = now.changed(&Change {
            unset: vec!["gain_max".to_owned()],
            no_from: vec!["gain_min".to_owned()],
            ..Change::default()
        });
        assert!(gone.from.is_empty() && gone.params.contains_key("gain_min"));
        // What cannot be kept.
        let mut bad = now.clone();
        bad.from.insert(
            "voltage".to_owned(),
            FigureFrom {
                whose: "heard".to_owned(),
                day: "yesterday".to_owned(),
                address: "the sheet".to_owned(),
                point: "middle".to_owned(),
                ..FigureFrom::default()
            },
        );
        bad.from.insert("colour".to_owned(), sheet("", ""));
        assert_eq!(
            bad.problems(),
            [
                "whose `colour` is cannot be said: the record has no such parameter",
                "whose voltage is: one of sheet, measured, model, typed",
                "which point voltage is: one of typical, least, most",
                "the day voltage was got is written like 2027-01-02",
                "where voltage was read is an address that begins http:// or https://, with no \
                 spaces",
            ]
        );
        // A catalogue with the seed's values and nothing of whose they
        // are is given that, and only for values that are the seed's.
        let mut have = seed();
        let tl072 = have.iter_mut().find(|part| part.id == "TL072").unwrap();
        tl072.from.clear();
        tl072.params.insert("slew".to_owned(), "16".to_owned());
        let gain = seed_gain(&have);
        assert_eq!(gain.len(), 1);
        assert!(gain[0].params.is_empty());
        assert!(gain[0].from.contains_key("gbw") && !gain[0].from.contains_key("slew"));
        assert!(
            gain[0]
                .said()
                .starts_with("TL072: whose the value is, and of what day, for aol gbw ib "),
            "{}",
            gain[0].said()
        );
        // Taking the seed's value takes whose it is.
        let had = have.iter().find(|part| part.id == "TL072").unwrap();
        let (taken, _) = seed_taken(had, &["slew".to_owned()]).unwrap();
        assert_eq!(taken.from["slew"].whose, "sheet");
    }
}
