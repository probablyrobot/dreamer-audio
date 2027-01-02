//! What the live engine plays for a part, kept beside the part: the
//! figures of its device's equations, how they were got, from what and
//! under what terms. No I/O.
//!
//! A record is never what decides a sound by itself. The live engine
//! plays what the netlist says, and so does ngspice: a record that was
//! read from the part's model says where that model's figures came
//! from, one that was fitted stands for a model the engine cannot play
//! part by part, and one from somewhere else plays only once it has
//! been made the part's model, for both.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::reference::is_day;

/// How a record's figures were got.
pub const HOW: [(&str, &str); 5] = [
    ("read", "read from a model's card, figure for figure"),
    (
        "fitted",
        "fitted to runs of the part's model in ngspice, with the error kept",
    ),
    ("measured", "measured on parts, by whoever the source names"),
    ("typed", "typed in by whoever keeps the catalogue"),
    (
        "stated",
        "the figures the part's own record states, with ours for what it does not",
    ),
];

/// What is said for a licence when the source states none.
pub const NONE_STATED: &str = "none stated";

/// The devices a record may be of, with the kinds of component each
/// plays and the word a `.model` card has for it; nothing for one that
/// is written as a subcircuit, there being no card of SPICE's for it.
pub const DEVICES: [(&str, &[&str], &str); 8] = [
    ("d", &["diode", "led", "zener"], "D"),
    ("npn", &["npn"], "NPN"),
    ("pnp", &["pnp"], "PNP"),
    ("njf", &["jfet_n"], "NJF"),
    ("pjf", &["jfet_p"], "PJF"),
    ("opamp", &["opamp"], ""),
    ("triode", &["triode"], ""),
    ("pentode", &["pentode"], ""),
];

/// The capacitor an op-amp written from its figures has its one pole
/// on, in farads. Ours: the slew rate and the gain-bandwidth fix only
/// the current and the transconductance that go with a capacitor, and
/// this is the one the op-amps that come with the app are written with.
pub const POLE: f64 = 53e-12;

/// What a clamp's diode drops when it stops an op-amp's output, in
/// volts: the source in series with it is the swing and this. Ours, of
/// `D_CLAMP` at the fraction of a milliampere a stage has.
pub const CLAMP: f64 = 0.6;

/// What an op-amp's record must state to be written as a model.
pub const OPAMP_NEEDS: [&str; 7] = ["gbw", "slew", "aol", "swing", "rin", "cin", "rout"];

/// Koren's figures, without which there is no tube.
pub const TRIODE_NEEDS: [&str; 5] = ["mu", "ex", "kg1", "kp", "kvb"];
pub const PENTODE_NEEDS: [&str; 6] = ["mu", "ex", "kg1", "kp", "kvb", "kg2"];

/// What of a model's card the live engine takes, for the letter of each
/// family of devices, each with its unit.
pub const TAKEN: [(&str, &[(&str, &str)]); 6] = [
    (
        "d",
        &[
            ("is", "A"),
            ("n", ""),
            ("rs", "Ω"),
            ("cjo", "F"),
            ("vj", "V"),
            ("m", ""),
            ("tt", "s"),
            ("bv", "V"),
            ("ibv", "A"),
        ],
    ),
    (
        "q",
        &[
            ("is", "A"),
            ("bf", ""),
            ("br", ""),
            ("nf", ""),
            ("nr", ""),
            ("vaf", "V"),
            ("var", "V"),
            ("ikf", "A"),
            ("ikr", "A"),
            ("ise", "A"),
            ("ne", ""),
            ("isc", "A"),
            ("nc", ""),
            ("rb", "Ω"),
            ("re", "Ω"),
            ("rc", "Ω"),
            ("cje", "F"),
            ("vje", "V"),
            ("mje", ""),
            ("cjc", "F"),
            ("vjc", "V"),
            ("mjc", ""),
            ("tf", "s"),
            ("tr", "s"),
        ],
    ),
    (
        "j",
        &[
            ("vto", "V"),
            ("beta", "A/V²"),
            ("lambda", "/V"),
            ("rd", "Ω"),
            ("rs", "Ω"),
            ("cgs", "F"),
            ("cgd", "F"),
            ("pb", "V"),
            ("is", "A"),
        ],
    ),
    // An op-amp as its sheet's figures: the gain-bandwidth product, the
    // slew rate in volts a microsecond, the gain at rest in decibels,
    // how far short of each supply the output stops, the current an
    // input takes, and the resistance and capacitance between the
    // inputs and of the output.
    (
        "opamp",
        &[
            ("gbw", "Hz"),
            ("slew", "V/µs"),
            ("aol", "dB"),
            ("swing", "V"),
            ("ib", "A"),
            ("rin", "Ω"),
            ("cin", "F"),
            ("rout", "Ω"),
        ],
    ),
    // A tube as Koren's equations have it, with the capacitances
    // between its electrodes and the resistance its grid conducts
    // through.
    (
        "triode",
        &[
            ("mu", ""),
            ("ex", ""),
            ("kg1", ""),
            ("kp", ""),
            ("kvb", ""),
            ("cgk", "F"),
            ("cgp", "F"),
            ("cpk", "F"),
            ("rgi", "Ω"),
        ],
    ),
    (
        "pentode",
        &[
            ("mu", ""),
            ("ex", ""),
            ("kg1", ""),
            ("kp", ""),
            ("kvb", ""),
            ("kg2", ""),
            ("cgk", "F"),
            ("cgp", "F"),
            ("cpk", "F"),
            ("rgi", "Ω"),
        ],
    ),
];

/// The letter of the family a device is of: `q` for `npn` and `pnp`.
pub fn family(device: &str) -> Option<&'static str> {
    match device {
        "d" => Some("d"),
        "npn" | "pnp" => Some("q"),
        "njf" | "pjf" => Some("j"),
        "opamp" => Some("opamp"),
        "triode" => Some("triode"),
        "pentode" => Some("pentode"),
        _ => None,
    }
}

/// What the live engine takes of a card of this family.
pub fn taken(family: &str) -> &'static [(&'static str, &'static str)] {
    TAKEN
        .iter()
        .find(|(of, _)| *of == family)
        .map_or(&[][..], |(_, takes)| takes)
}

/// What a record of this family cannot be written as a model without.
pub fn needs(family: &str) -> &'static [&'static str] {
    match family {
        "opamp" => &OPAMP_NEEDS,
        "triode" => &TRIODE_NEEDS,
        "pentode" => &PENTODE_NEEDS,
        _ => &[],
    }
}

/// Whether a device's model is a card of SPICE's, and not a subcircuit
/// written from its figures.
pub fn is_card(device: &str) -> bool {
    DEVICES
        .iter()
        .any(|(of, _, word)| *of == device && !word.is_empty())
}

/// The device that plays a kind of component.
pub fn device_of(kind: &str) -> Option<&'static str> {
    DEVICES
        .iter()
        .find(|(_, kinds, _)| kinds.contains(&kind))
        .map(|(device, _, _)| *device)
}

/// The live engine's figures for one part.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reduced {
    /// Which device's equations: see [`DEVICES`].
    pub device: String,
    /// The figures, by the name a `.model` card has for each, in lower
    /// case, each a number as a program writes one (`2.52e-9`).
    pub params: BTreeMap<String, String>,
    /// How they were got: see [`HOW`].
    pub how: String,
    /// The model they were read from or fitted to; nothing for figures
    /// that are of no model.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub of: String,
    /// Where they came from: a file of a project, a paper, a bench.
    pub source: String,
    /// The terms the source states for them, or [`NONE_STATED`].
    pub license: String,
    /// The day they were got.
    pub day: String,
    /// How far a fit is from what it was fitted to, in words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

fn plain(what: &str, text: &str, needed: bool) -> Option<String> {
    if text.is_empty() {
        return needed.then(|| format!("{what} is not said"));
    }
    if text.chars().count() > crate::parts::LONGEST_TEXT {
        return Some(format!(
            "{what} is longer than {} characters",
            crate::parts::LONGEST_TEXT
        ));
    }
    text.chars()
        .any(char::is_control)
        .then(|| format!("{what} has a character that is not text in it"))
}

impl Reduced {
    /// Everything about the record that cannot be kept, in words.
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        let Some(family) = family(&self.device) else {
            found.push(format!(
                "`{}` is not a device the live engine has: {}",
                self.device.replace(|c: char| c.is_control(), " "),
                DEVICES
                    .iter()
                    .map(|(device, _, _)| *device)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            return found;
        };
        if !HOW.iter().any(|(how, _)| *how == self.how) {
            found.push(format!(
                "how the figures were got is one of {}",
                HOW.iter()
                    .map(|(how, _)| *how)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if self.params.is_empty() {
            found.push("a record has at least one figure".to_owned());
        }
        let takes = taken(family);
        for (name, value) in &self.params {
            if !takes.iter().any(|(taken, _)| taken == name) {
                found.push(format!(
                    "`{}` is not a figure the live engine takes of such a device: {}",
                    name.replace(|c: char| c.is_control(), " "),
                    takes
                        .iter()
                        .map(|(name, _)| *name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            } else if !value.parse::<f64>().is_ok_and(f64::is_finite)
                || !value
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
            {
                found.push(format!(
                    "{name} is a number written as a program writes one, like 2.52e-9"
                ));
            }
        }
        let lacks: Vec<&str> = needs(family)
            .iter()
            .copied()
            .filter(|name| !self.params.contains_key(*name))
            .collect();
        if !lacks.is_empty() {
            found.push(format!(
                "{} cannot be written as a model without {}",
                match family {
                    "opamp" => "an op-amp",
                    _ => "a tube",
                },
                lacks.join(", ")
            ));
        }
        for (name, least) in [
            ("gbw", 0.0),
            ("slew", 0.0),
            ("rin", 0.0),
            ("rout", 0.0),
            ("kg1", 0.0),
            ("kg2", 0.0),
            ("kp", 0.0),
            ("mu", 0.0),
            ("rgi", 0.0),
        ] {
            if !is_card(&self.device) && self.number(name).is_some_and(|value| value <= least) {
                found.push(format!("{name} is more than nothing"));
            }
        }
        // An input current below nothing is one that flows out of the
        // inputs.
        for name in ["swing", "cin", "cgk", "cgp", "cpk", "kvb"] {
            if !is_card(&self.device) && self.number(name).is_some_and(|value| value < 0.0) {
                found.push(format!("{name} is not less than nothing"));
            }
        }
        if !self.of.is_empty()
            && let Some(problem) = crate::models::name_problem(&self.of)
        {
            found.push(problem);
        }
        if matches!(self.how.as_str(), "read" | "fitted") && self.of.is_empty() {
            found.push(format!(
                "figures that were {} say which model they are of",
                self.how
            ));
        }
        found.extend(plain("where the figures came from", &self.source, true));
        found.extend(plain(
            "the licence (say `none stated` where the source states none)",
            &self.license,
            true,
        ));
        found.extend(plain("the fit's error", &self.error, self.how == "fitted"));
        found.extend(plain("the note", &self.note, false));
        if !is_day(&self.day) {
            found.push("the day the figures were got is written like 2026-12-27".to_owned());
        }
        found
    }

    /// A figure as a number.
    pub fn number(&self, name: &str) -> Option<f64> {
        self.params.get(name)?.parse().ok()
    }

    /// The model these figures make, under a name: a `.model` card, or
    /// for an op-amp or a tube the subcircuit written from them, which
    /// uses `D_CLAMP` or `D_GRID` of the library that comes with the
    /// app.
    pub fn card(&self, name: &str) -> String {
        let of = |figure: &str| self.number(figure).unwrap_or(0.0);
        let num = crate::netlist::num;
        match self.device.as_str() {
            // One pole and an input stage that runs out of current, as
            // the op-amps that come with the app: the stage's current
            // is what charges the pole's capacitor at the slew rate,
            // its transconductance what gives the gain-bandwidth with
            // that capacitor, and the resistor across the capacitor
            // what gives the gain at rest.
            "opamp" => {
                let most = of("slew") * 1e6 * POLE;
                let transconductance = core::f64::consts::TAU * of("gbw") * POLE;
                let across = 10_f64.powf(of("aol") / 20.0) / transconductance;
                let source = of("swing") + CLAMP;
                let mut lines = vec![
                    format!(".subckt {name} inp inn vp vn out"),
                    format!("Rid inp inn {}", num(of("rin"))),
                ];
                if of("cin") > 0.0 {
                    lines.push(format!("Cid inp inn {}", num(of("cin"))));
                }
                // A current that flows out of the inputs is written
                // with its sign.
                if of("ib") != 0.0 {
                    lines.push(format!("Ibp inp 0 {}", num(of("ib"))));
                    lines.push(format!("Ibn inn 0 {}", num(of("ib"))));
                }
                lines.extend([
                    "Bmid mid 0 V=(V(vp)+V(vn))/2".to_owned(),
                    format!(
                        "Bg1 mid x I={}*tanh({}*V(inp,inn))",
                        num(most),
                        num(transconductance / most)
                    ),
                    format!("Rp x mid {}", num(across)),
                    format!("Cp x mid {}", num(POLE)),
                    format!("Vhi vp chi {}", num(source)),
                    "Dhi x chi D_CLAMP".to_owned(),
                    format!("Vlo clo vn {}", num(source)),
                    "Dlo clo x D_CLAMP".to_owned(),
                    "E1 xo 0 x 0 1".to_owned(),
                    format!("Ro xo out {}", num(of("rout"))),
                    format!(".ends {name}"),
                ]);
                return lines.join("\n");
            }
            "triode" | "pentode" => {
                let pentode = self.device == "pentode";
                let figures: Vec<String> = needs(&self.device)
                    .iter()
                    .map(|figure| format!("{figure}={}", num(of(figure))))
                    .collect();
                let mut lines = vec![
                    if pentode {
                        format!(".subckt {name} p g2 g k")
                    } else {
                        format!(".subckt {name} p g k")
                    },
                    format!(".param {}", figures.join(" ")),
                ];
                if pentode {
                    lines.extend([
                        "Be1 e1 0 V=max(V(g2,k),1)/kp*ln(1+exp(kp*(1/mu+V(g,k)/max(V(g2,k),1))))"
                            .to_owned(),
                        "Re1 e1 0 1G".to_owned(),
                        "Bg1 p k I=2*uramp(V(e1))**ex/kg1*atan(V(p,k)/kvb)".to_owned(),
                        "Bg2 g2 k I=uramp(V(g2,k)/mu+V(g,k))**ex/kg2".to_owned(),
                    ]);
                } else {
                    lines.extend([
                        "Be1 e1 0 V=V(p,k)/kp*ln(1+exp(kp*(1/mu+V(g,k)/sqrt(kvb+V(p,k)*V(p,k)))))"
                            .to_owned(),
                        "Re1 e1 0 1G".to_owned(),
                        "Bg1 p k I=2*uramp(V(e1))**ex/kg1".to_owned(),
                    ]);
                }
                lines.push("Rpk p k 1G".to_owned());
                for (figure, line) in [("cgk", "Cgk g k"), ("cgp", "Cgp g p"), ("cpk", "Cpk p k")] {
                    if of(figure) > 0.0 {
                        lines.push(format!("{line} {}", num(of(figure))));
                    }
                }
                if of("rgi") > 0.0 {
                    lines.push(format!("Rgi g gi {}", num(of("rgi"))));
                    lines.push("Dgi gi k D_GRID".to_owned());
                }
                lines.push(format!(".ends {name}"));
                return lines.join("\n");
            }
            _ => {}
        }
        let word = DEVICES
            .iter()
            .find(|(device, _, _)| *device == self.device)
            .map_or("D", |(_, _, word)| *word);
        let figures: Vec<String> = self
            .params
            .iter()
            .map(|(key, value)| format!("{}={value}", key.to_ascii_uppercase()))
            .collect();
        format!(".model {name} {word}({})", figures.join(" "))
    }

    /// The figures in a line, each with its unit.
    pub fn figures(&self) -> String {
        let takes = family(&self.device).map_or(&[][..], taken);
        takes
            .iter()
            .filter_map(|(name, unit)| Some(figure(name, self.number(name)?, unit)))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Where the figures came from, in a sentence without its full stop.
    pub fn from(&self) -> String {
        let how = match (self.how.as_str(), self.of.as_str()) {
            ("read", of) => format!("read from the model {of}"),
            ("fitted", of) => format!("fitted to the model {of} ({})", self.error),
            ("measured", "") => "measured".to_owned(),
            ("measured", of) => format!("measured, and written as the model {of}"),
            ("stated", of) => {
                format!("as the part's record states them, and written as the model {of}")
            }
            (_, "") => "typed in".to_owned(),
            (_, of) => format!("typed in, and written as the model {of}"),
        };
        format!(
            "{how} on {}; from {}; licence: {}",
            self.day, self.source, self.license
        )
    }
}

/// One figure as it is said: its name as a card has it, and its
/// value with its unit, or as a plain number where it has none.
pub fn figure(name: &str, value: f64, unit: &str) -> String {
    let name = name.to_ascii_uppercase();
    if unit.is_empty() {
        let written = format!("{value:.6}");
        let written = written.trim_end_matches('0').trim_end_matches('.');
        format!("{name} {written}")
    } else {
        format!("{name} {}", crate::results::eng(value, unit))
    }
}

/// A source of figures that comes with the app: whose it is, where, as
/// of which commit, under what terms, and the day it was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub id: String,
    pub name: String,
    pub address: String,
    pub commit: String,
    pub license: String,
    pub copyright: String,
    pub read: String,
    /// What of it is taken and what is not, in words.
    pub taken: String,
}

/// One part's figures in a source that comes with the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offered {
    /// The part's number, as the source writes it.
    pub part: String,
    /// The kind of component it is.
    pub kind: String,
    /// Which [`Origin`].
    pub from: String,
    /// The file of the source it is in.
    pub file: String,
    pub device: String,
    pub how: String,
    pub params: BTreeMap<String, String>,
    /// What the source itself names as where its figures are from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cited: String,
    /// What the source states for the part that is not taken.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub besides: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seed {
    format: u32,
    origins: Vec<Origin>,
    records: Vec<Offered>,
    /// What of the sources was left, each with its reason.
    left: Vec<String>,
}

const SEED: &str = include_str!("../parts/live-seed.json");

/// The figures that come with the app: other people's, each under its
/// source's terms and named with them. None is in use until somebody
/// takes it for a part.
pub fn offered() -> (Vec<Origin>, Vec<Offered>, Vec<String>) {
    let seed: Seed = serde_json::from_str(SEED).expect("the seed of live figures reads");
    assert_eq!(
        seed.format, 1,
        "the seed of live figures is in a format this build reads"
    );
    (seed.origins, seed.records, seed.left)
}

impl Offered {
    /// The record this makes for a part once it is the model `of`.
    pub fn record(&self, origin: &Origin, of: &str) -> Reduced {
        let mut note = String::new();
        if !self.cited.is_empty() {
            note.push_str(&format!("The source names {} for it. ", self.cited));
        }
        if !self.besides.is_empty() {
            note.push_str(&format!("Not taken of it: {}.", self.besides));
        }
        Reduced {
            device: self.device.clone(),
            params: self.params.clone(),
            how: self.how.clone(),
            of: of.to_owned(),
            source: format!(
                "{}, {} at commit {}, {} ({})",
                origin.name,
                self.file,
                &origin.commit[..origin.commit.len().min(12)],
                origin.address,
                origin.copyright
            ),
            license: origin.license.clone(),
            day: origin.read.clone(),
            error: String::new(),
            note: note.trim_end().to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diode() -> Reduced {
        Reduced {
            device: "d".to_owned(),
            params: [("is", "2.52e-9"), ("n", "1.752")]
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            how: "read".to_owned(),
            of: "D_SIGNAL".to_owned(),
            source: "the app's own library".to_owned(),
            license: NONE_STATED.to_owned(),
            day: "2026-12-27".to_owned(),
            error: String::new(),
            note: String::new(),
        }
    }

    #[test]
    fn a_record_is_a_card_and_says_where_it_is_from() {
        let record = diode();
        assert_eq!(record.problems(), Vec::<String>::new());
        assert_eq!(record.card("X"), ".model X D(IS=2.52e-9 N=1.752)");
        assert_eq!(record.figures(), "IS 2.52 nA, N 1.752");
        assert_eq!(
            record.from(),
            "read from the model D_SIGNAL on 2026-12-27; from the app's own library; licence: \
             none stated"
        );
    }

    #[test]
    fn what_cannot_be_kept_is_said() {
        let wrong = |change: &dyn Fn(&mut Reduced)| {
            let mut record = diode();
            change(&mut record);
            record.problems().join("; ")
        };
        assert!(wrong(&|r| r.device = "transformer".to_owned()).contains("not a device"));
        assert!(wrong(&|r| r.how = "guessed".to_owned()).contains("read, fitted, measured, typed"));
        assert!(
            wrong(&|r| {
                r.params.insert("bf".to_owned(), "100".to_owned());
            })
            .contains("`bf` is not a figure")
        );
        // A number and nothing else: a card is made of it.
        for bad in ["2.52n", "1)", "nan", "inf", "1 .include x", ""] {
            assert!(
                wrong(&|r| {
                    r.params.insert("is".to_owned(), bad.to_owned());
                })
                .contains("is is a number"),
                "{bad}"
            );
        }
        assert!(wrong(&|r| r.license = String::new()).contains("the licence"));
        assert!(wrong(&|r| r.source = String::new()).contains("is not said"));
        assert!(wrong(&|r| r.day = "today".to_owned()).contains("the day"));
        assert!(wrong(&|r| r.of = String::new()).contains("which model"));
        assert!(wrong(&|r| r.how = "fitted".to_owned()).contains("the fit's error"));
        assert!(!wrong(&|r| r.of = "a b".to_owned()).is_empty());
    }

    /// Every figure that comes with the app is one a record can keep,
    /// from a source that says its terms, and of a part named once for
    /// a source.
    #[test]
    fn the_figures_that_come_with_the_app_can_each_be_kept() {
        let (origins, records, left) = offered();
        assert!(!records.is_empty() && !left.is_empty());
        for origin in &origins {
            assert!(crate::parts::is_address(&origin.address), "{}", origin.id);
            assert!(is_day(&origin.read), "{}", origin.id);
            assert_eq!(origin.commit.len(), 40, "{}", origin.id);
            assert!(!origin.license.is_empty() && !origin.copyright.is_empty());
        }
        let mut seen = std::collections::BTreeSet::new();
        for offer in &records {
            let origin = origins
                .iter()
                .find(|origin| origin.id == offer.from)
                .unwrap_or_else(|| panic!("{} names a source there is", offer.part));
            assert_eq!(
                device_of(&offer.kind),
                Some(offer.device.as_str()),
                "{}",
                offer.part
            );
            let record = offer.record(origin, "NAME");
            assert_eq!(record.problems(), Vec::<String>::new(), "{}", offer.part);
            assert!(
                seen.insert((offer.from.clone(), offer.part.to_ascii_lowercase())),
                "{} is there twice",
                offer.part
            );
        }
    }

    /// An op-amp's figures are written as the model the op-amps that
    /// come with the app are: the stage's current is the slew rate into
    /// the pole's capacitor, its slope the gain-bandwidth's, and the
    /// resistor across the capacitor the gain at rest.
    #[test]
    fn an_op_amps_figures_are_written_as_a_model_with_one_pole_and_a_stage_that_runs_out() {
        let mut record = Reduced {
            device: "opamp".to_owned(),
            params: [
                ("gbw", "3e6"),
                ("slew", "13"),
                ("aol", "100"),
                ("swing", "1.5"),
                ("ib", "2e-7"),
                ("rin", "1e6"),
                ("cin", "3e-12"),
                ("rout", "100"),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
            how: "stated".to_owned(),
            of: "X_LIVE".to_owned(),
            source: "its record".to_owned(),
            license: NONE_STATED.to_owned(),
            day: "2026-12-27".to_owned(),
            ..Reduced::default()
        };
        assert_eq!(record.problems(), Vec::<String>::new());
        let card = record.card("X_LIVE");
        // 13 V/us into 53 pF is 689 uA; 2 pi 3 MHz 53 pF is 0.999 mS,
        // which over 689 uA is 1.45 a volt; a gain of 100 000 over
        // 0.999 mS is 100.1 megohms.
        for line in [
            ".subckt X_LIVE inp inn vp vn out",
            "Ibp inp 0 2e-7",
            "Ibn inn 0 2e-7",
            "Bg1 mid x I=6.89e-4*tanh(1.44996584e0*V(inp,inn))",
            "Rp x mid 1.00097448e8",
            "Cp x mid 5.3e-11",
            "Vhi vp chi 2.1e0",
            "Dhi x chi D_CLAMP",
            "Ro xo out 1e2",
            ".ends X_LIVE",
        ] {
            assert!(card.lines().any(|has| has == line), "{line}:\n{card}");
        }
        assert_eq!(
            record.figures(),
            "GBW 3.00 MHz, SLEW 13.0 V/µs, AOL 100 dB, SWING 1.50 V, IB 200 nA, RIN 1.00 MΩ, \
             CIN 3.00 pF, ROUT 100 Ω"
        );
        assert_eq!(
            record.from(),
            "as the part's record states them, and written as the model X_LIVE on 2026-12-27; \
             from its record; licence: none stated"
        );
        // One that flows out of the inputs is written with its sign.
        record.params.insert("ib".to_owned(), "-2e-7".to_owned());
        assert_eq!(record.problems(), Vec::<String>::new());
        assert!(
            record
                .card("X_LIVE")
                .contains("Ibp inp 0 -2e-7\nIbn inn 0 -2e-7\n")
        );
        // No input current, no lines for it.
        record.params.insert("ib".to_owned(), "0".to_owned());
        assert!(!record.card("X_LIVE").contains("Ibp"));
        // What it cannot be written without, and what cannot be.
        record.params.remove("slew");
        record.params.insert("gbw".to_owned(), "0".to_owned());
        assert_eq!(
            record.problems(),
            [
                "an op-amp cannot be written as a model without slew",
                "gbw is more than nothing"
            ]
        );
    }

    /// A pentode's figures are Koren's, written as his equations.
    #[test]
    fn a_tubes_figures_are_written_as_korens_equations() {
        let record = Reduced {
            device: "pentode".to_owned(),
            params: [
                ("mu", "11"),
                ("ex", "1.35"),
                ("kg1", "650"),
                ("kp", "60"),
                ("kvb", "24"),
                ("kg2", "4200"),
                ("cgp", "1e-12"),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
            how: "typed".to_owned(),
            source: "a fit".to_owned(),
            license: NONE_STATED.to_owned(),
            day: "2026-12-27".to_owned(),
            ..Reduced::default()
        };
        assert_eq!(record.problems(), Vec::<String>::new());
        assert_eq!(
            record.card("P"),
            ".subckt P p g2 g k\n\
             .param mu=1.1e1 ex=1.35e0 kg1=6.5e2 kp=6e1 kvb=2.4e1 kg2=4.2e3\n\
             Be1 e1 0 V=max(V(g2,k),1)/kp*ln(1+exp(kp*(1/mu+V(g,k)/max(V(g2,k),1))))\n\
             Re1 e1 0 1G\n\
             Bg1 p k I=2*uramp(V(e1))**ex/kg1*atan(V(p,k)/kvb)\n\
             Bg2 g2 k I=uramp(V(g2,k)/mu+V(g,k))**ex/kg2\n\
             Rpk p k 1G\n\
             Cgp g p 1e-12\n\
             .ends P"
        );
        assert!(!is_card("pentode") && is_card("npn"));
        assert_eq!(device_of("triode"), Some("triode"));
    }
}
