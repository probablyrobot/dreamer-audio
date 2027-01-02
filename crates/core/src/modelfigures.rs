//! What a model was measured to do, beside what a part's record says
//! the part does.
//!
//! A model that loads and does what its kind does may still be another
//! part's, or a typical one where the record gives a range. The figures
//! a record has (`crate::parts::PARAMS`) are measured from the model in
//! small circuits by the backend, and held against the record here. The
//! record is what the catalogue says of the part: nothing here reads a
//! datasheet.

use serde::{Deserialize, Serialize};

use crate::parts::Part;
use crate::results::eng;

/// One thing a model was measured to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Figure {
    /// Which figure of a record it is: `gain`, `idss`, `vgs_off`,
    /// `zener_voltage`, `gbw`, `slew`, `swing`.
    pub name: String,
    pub value: f64,
    /// The circuit it was measured in, as the words after the value.
    pub how: String,
}

impl Figure {
    pub fn new(name: &str, value: f64, how: impl Into<String>) -> Self {
        Self {
            name: name.to_owned(),
            value,
            how: how.into(),
        }
    }

    /// The value as it is written.
    pub fn written(&self) -> String {
        written(&self.name, self.value)
    }
}

/// A figure as it is written: a gain as a number, a slew rate in volts
/// a microsecond as a record has it.
fn written(name: &str, value: f64) -> String {
    match name {
        "gain" => format!("{value:.0}"),
        "slew" => format!("{} V/µs", short(value)),
        "idss" | "plate_current" | "screen_current" | "grid_current" | "screen_current_low" => {
            eng(value, "A")
        }
        "gm" => eng(value, "A/V"),
        "mu" => short(value),
        "plate_resistance" => eng(value, "Ω"),
        "gbw" => eng(value, "Hz"),
        _ => eng(value, "V"),
    }
}

fn short(value: f64) -> String {
    if value.abs() >= 100.0 {
        format!("{value:.0}")
    } else if value.abs() >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    }
}

/// What a figure is called where it is said.
fn called(name: &str) -> &'static str {
    match name {
        "gain" => "current gain",
        "idss" => "saturation current",
        "vgs_off" => "cut-off voltage",
        "zener_voltage" => "zener voltage",
        "gbw" => "gain-bandwidth product",
        "slew" => "slew rate",
        "swing" => "output stops short of its supply by",
        "plate_current" => "plate current",
        "screen_current" => "screen current",
        "gm" => "transconductance",
        "mu" => "amplification factor",
        "plate_resistance" => "plate resistance",
        "grid_current" => "grid current",
        "screen_current_low" => "screen current with its plate pulled low",
        _ => "figure",
    }
}

/// How far a measured figure may be from a record's single figure and
/// be taken to agree with it, as a ratio either way. Ours: such a
/// figure of a sheet is a typical one, and a model is made to a typical
/// part, so a half more or a third less is the same part.
pub const TYPICAL: f64 = 1.5;

/// How far a zener's voltage may be from its record's where the record
/// states no tolerance, as a share. Ours.
pub const ZENER: f64 = 0.1;

/// The operating point a tube's record states its sheet's figures at:
/// the plate's voltage, the grid's, and a pentode's screen's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub plate: f64,
    pub grid: f64,
    /// Where the record states the grid's voltage from and to and no
    /// one figure: the two, of which `grid` is the middle.
    pub grid_range: Option<(f64, f64)>,
    pub screen: Option<f64>,
}

impl Point {
    /// The grid's voltage as a measurement says it: the figure, and
    /// where it is the middle of a range, whose range and that the
    /// middle is the one point taken.
    pub fn grid_said(&self) -> String {
        let volts = crate::results::eng(self.grid, "V");
        match self.grid_range {
            Some((from, to)) => format!(
                "{volts} on its grid (the middle, which is our choice, of the {} to {} its \
                 record states)",
                crate::results::eng(from, "V"),
                crate::results::eng(to, "V")
            ),
            None => format!("{volts} on its grid"),
        }
    }
}

/// The point a tube's record states, or what it lacks to state one.
pub fn point(part: &Part) -> Result<Point, String> {
    let pentode = part.kind == "pentode";
    let mut lacking = Vec::new();
    let mut read = |name: &str, wanted: bool| {
        let value = part.number(name);
        if value.is_none() && wanted {
            lacking.push(format!("`{name}`"));
        }
        value
    };
    // The grid's own figure goes first; a record with none and a range
    // has its middle.
    let grid_range = match (
        part.number("point_grid"),
        part.number("point_grid_min"),
        part.number("point_grid_max"),
    ) {
        (None, Some(from), Some(to)) => Some((from.min(to), from.max(to))),
        _ => None,
    };
    let (plate, grid, screen) = (
        read("point_plate", true),
        match grid_range {
            Some((from, to)) => Some((from + to) / 2.0),
            None => read("point_grid", true),
        },
        read("point_screen", pentode),
    );
    match (plate, grid) {
        (Some(plate), Some(grid)) if lacking.is_empty() && plate > 0.0 => Ok(Point {
            plate,
            grid,
            grid_range,
            screen: screen.filter(|_| pentode),
        }),
        (Some(plate), _) if plate <= 0.0 => Err(format!(
            "the record of {} states a plate voltage that is not over nothing",
            part.id
        )),
        _ => Err(format!(
            "the record of {} does not state the operating point its sheet's figures are at \
             ({} {} missing): a tube's figures are measured at its own sheet's point and at no \
             other. Give them from the sheet, with what it states there (`plate_current`, \
             `gm`, `mu`, `plate_resistance`{}), and where the sheet is: `daudio parts edit {} \
             --param point_plate=250 --param point_grid=-2 ... --source \"ADDRESS, DAY\"`",
            part.id,
            lacking.join(", "),
            if lacking.len() == 1 { "is" } else { "are" },
            if pentode { ", `screen_current`" } else { "" },
            part.id,
        )),
    }
}

/// What a record says of a figure.
#[derive(Debug, Clone, PartialEq)]
enum Stated {
    /// From and to, either of which may not be said.
    Range(Option<f64>, Option<f64>),
    /// One figure, and the share it may be off by.
    Within(f64, f64),
    /// One typical figure.
    Typical(f64),
}

fn stated(part: &Part, name: &str) -> Option<Stated> {
    let range = |least: &str, most: &str| {
        let (least, most) = (part.number(least), part.number(most));
        (least.is_some() || most.is_some()).then_some(Stated::Range(least, most))
    };
    match name {
        "gain" => range("gain_min", "gain_max"),
        "idss" => range("idss_min", "idss_max"),
        "vgs_off" => range("vgs_off_min", "vgs_off_max"),
        "zener_voltage" => part.number("zener_voltage").map(|volts| {
            Stated::Within(
                volts,
                part.number("tolerance")
                    .map_or(ZENER, |percent| percent / 100.0),
            )
        }),
        "gbw" | "slew" | "swing" | "plate_current" | "screen_current" | "mu"
        | "plate_resistance" => part.number(name).map(Stated::Typical),
        // A record has it in milliamperes a volt, as a sheet does.
        "gm" => part.number(name).map(|per| Stated::Typical(per * 1e-3)),
        _ => None,
    }
}

/// How a figure stands to its record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Agrees,
    Differs,
    /// The record has no such figure.
    NotStated,
}

/// A figure beside its record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Compared {
    pub name: String,
    pub value: f64,
    pub how: String,
    /// What the record says of it, as written; nothing where it says
    /// nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stated: String,
    pub verdict: Verdict,
}

impl Compared {
    /// A line: the figure, how it was measured, and how it stands.
    pub fn line(&self) -> String {
        let measured = format!(
            "{} {} {}",
            called(&self.name),
            written(&self.name, self.value),
            self.how
        );
        match self.verdict {
            Verdict::Agrees => format!("{measured}: agrees with the record's {}", self.stated),
            Verdict::Differs => format!("{measured}: DIFFERS from the record's {}", self.stated),
            Verdict::NotStated => format!("{measured}: the record states none"),
        }
    }
}

/// Each figure beside what the part's record says of it.
pub fn compared(figures: &[Figure], part: &Part) -> Vec<Compared> {
    figures
        .iter()
        .map(|figure| {
            let name = figure.name.as_str();
            let value = figure.value;
            let (said, verdict) = match stated(part, name) {
                None => (String::new(), Verdict::NotStated),
                Some(Stated::Range(least, most)) => {
                    // A cut-off voltage's two ends are written either way
                    // round.
                    let (least, most) = match (least, most) {
                        (Some(a), Some(b)) if a > b => (Some(b), Some(a)),
                        other => other,
                    };
                    let inside = least.is_none_or(|least| value >= least)
                        && most.is_none_or(|most| value <= most);
                    let said = match (least, most) {
                        (Some(least), Some(most)) => {
                            format!("{} to {}", written(name, least), written(name, most))
                        }
                        (Some(least), None) => format!("{} or more", written(name, least)),
                        (None, Some(most)) => format!("{} or less", written(name, most)),
                        (None, None) => String::new(),
                    };
                    let verdict = if inside {
                        Verdict::Agrees
                    } else {
                        Verdict::Differs
                    };
                    (said, verdict)
                }
                Some(Stated::Within(record, share)) => {
                    let off = (value - record).abs() <= record.abs() * share;
                    (
                        format!("{} (within {:.0} %)", written(name, record), share * 100.0),
                        if off {
                            Verdict::Agrees
                        } else {
                            Verdict::Differs
                        },
                    )
                }
                Some(Stated::Typical(record)) => {
                    let ratio = if record == 0.0 {
                        f64::INFINITY
                    } else {
                        value / record
                    };
                    let near = ratio > 0.0 && (1.0 / TYPICAL..=TYPICAL).contains(&ratio);
                    (
                        written(name, record),
                        if near {
                            Verdict::Agrees
                        } else {
                            Verdict::Differs
                        },
                    )
                }
            };
            Compared {
                name: figure.name.clone(),
                value,
                how: figure.how.clone(),
                stated: said,
                verdict,
            }
        })
        .collect()
}

/// What limits the comparison, said once under it.
/// What limits a tube's comparison, said once under it.
pub const TUBE_LIMITS: &str = "Each figure was measured at the operating point the part's record \
     states, with ideal supplies on every electrode. The record's figures there are its sheet's \
     typical ones, which a model agrees with from a third less to a half more (ours). The grid \
     current, and a pentode's screen current with its plate pulled low, are in no record: they \
     say whether the model has them at all.";

pub const LIMITS: &str = "The record is what the catalogue says of the part, not its datasheet \
     read again, and it does not say at what current or voltage its figures hold; each figure \
     here says where it was measured. A single figure of a record is taken as a typical one, \
     which a model agrees with from a third less to a half more (ours).";

/// The comparison as text: a line for each figure, with whose record it
/// is.
pub fn text(model: &str, part: &Part, compared: &[Compared]) -> String {
    let mut text = format!("{model} beside the record of {}:\n", part.id);
    if compared.is_empty() {
        text.push_str(&format!(
            "  nothing: no figure of a {} is measured from a model\n",
            part.kind
        ));
        return text;
    }
    for one in compared {
        text.push_str(&format!("  {}\n", one.line()));
    }
    text
}

/// The figures alone, where there is no record to hold them against.
pub fn measured_text(model: &str, figures: &[Figure]) -> String {
    let mut text = format!("{model} as it was measured:\n");
    for figure in figures {
        text.push_str(&format!(
            "  {} {} {}\n",
            called(&figure.name),
            figure.written(),
            figure.how
        ));
    }
    text
}

/// The comparison in a sentence, for a model's note: which figures
/// agree, which differ and which the record does not state.
pub fn summary(part: &Part, compared: &[Compared], day: &str) -> String {
    let named = |verdict: Verdict| {
        let mut names: Vec<&str> = Vec::new();
        for one in compared.iter().filter(|one| one.verdict == verdict) {
            if !names.contains(&one.name.as_str()) {
                names.push(&one.name);
            }
        }
        names
    };
    let differs = named(Verdict::Differs);
    // A figure measured at several places agrees only if it does at each.
    let agrees: Vec<&str> = named(Verdict::Agrees)
        .into_iter()
        .filter(|name| !differs.contains(name))
        .collect();
    let unstated = named(Verdict::NotStated);
    let mut parts = Vec::new();
    if !agrees.is_empty() {
        parts.push(format!("{} as the record says", agrees.join(", ")));
    }
    if !differs.is_empty() {
        parts.push(format!("{} NOT as the record says", differs.join(", ")));
    }
    if !unstated.is_empty() {
        parts.push(format!("{} not in the record", unstated.join(", ")));
    }
    if parts.is_empty() {
        return format!(
            "Held against the record of {} on {day}: no figure of its kind is measured.",
            part.id
        );
    }
    format!(
        "Held against the record of {} on {day}: {}.",
        part.id,
        parts.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(kind: &str, params: &[(&str, &str)]) -> Part {
        Part {
            id: "P1".to_owned(),
            kind: kind.to_owned(),
            params: params
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            ..Part::default()
        }
    }

    #[test]
    fn a_range_is_agreed_with_inside_it_and_a_typical_figure_near_it() {
        let transistor = part("npn", &[("gain_min", "300"), ("gain_max", "900")]);
        let found = compared(
            &[
                Figure::new("gain", 450.0, "at 1.00 mA and 5.65 V"),
                Figure::new("gain", 120.0, "at 10.0 mA and 5.70 V"),
            ],
            &transistor,
        );
        assert_eq!(
            found[0].line(),
            "current gain 450 at 1.00 mA and 5.65 V: agrees with the record's 300 to 900"
        );
        assert_eq!(found[1].verdict, Verdict::Differs);
        assert_eq!(
            summary(&transistor, &found, "2027-01-01"),
            "Held against the record of P1 on 2027-01-01: gain NOT as the record says."
        );

        // A cut-off voltage's ends are negative, written least first or
        // not; one end alone is a limit.
        let jfet = part(
            "jfet_n",
            &[
                ("vgs_off_min", "-0.3"),
                ("vgs_off_max", "-1.5"),
                ("idss_min", "0.2m"),
            ],
        );
        let found = compared(
            &[
                Figure::new("vgs_off", -0.8, "where it carries 8.00 nA"),
                Figure::new("idss", 0.1e-3, "with 15 V across it"),
            ],
            &jfet,
        );
        assert_eq!(found[0].verdict, Verdict::Agrees);
        assert_eq!(found[0].stated, "-1.50 V to -300 mV");
        assert_eq!(found[1].verdict, Verdict::Differs);
        assert_eq!(found[1].stated, "200 µA or more");

        let amplifier = part("opamp", &[("gbw", "3M"), ("slew", "13")]);
        let found = compared(
            &[
                Figure::new("gbw", 4.4e6, "from a gain of 101"),
                Figure::new("gbw", 4.6e6, "from a gain of 101"),
                Figure::new("slew", 8.7, "of a follower's step"),
                Figure::new("swing", 1.4, "towards the positive supply"),
            ],
            &amplifier,
        );
        let verdicts: Vec<Verdict> = found.iter().map(|one| one.verdict).collect();
        assert_eq!(
            verdicts,
            [
                Verdict::Agrees,
                Verdict::Differs,
                Verdict::Agrees,
                Verdict::NotStated
            ]
        );
        assert_eq!(
            found[2].line(),
            "slew rate 8.70 V/µs of a follower's step: agrees with the record's 13.0 V/µs"
        );
        assert_eq!(
            summary(&amplifier, &found, "2027-01-01"),
            "Held against the record of P1 on 2027-01-01: slew as the record says; gbw NOT as \
             the record says; swing not in the record."
        );
    }

    #[test]
    fn a_zener_is_held_to_its_tolerance_or_to_a_tenth() {
        let loose = part("zener", &[("zener_voltage", "5.1")]);
        let tight = part("zener", &[("zener_voltage", "5.1"), ("tolerance", "2%")]);
        let figure = [Figure::new("zener_voltage", 5.4, "at 5.00 mA")];
        assert_eq!(compared(&figure, &loose)[0].verdict, Verdict::Agrees);
        let held = &compared(&figure, &tight)[0];
        assert_eq!(held.verdict, Verdict::Differs);
        assert_eq!(held.stated, "5.10 V (within 2 %)");
    }

    /// A record that states the grid's voltage from and to, and no one
    /// figure, has its point at the middle of the two, and the point
    /// says whose the range is and whose the middle; a figure of its
    /// own goes before a range.
    #[test]
    fn a_grid_stated_as_a_range_is_taken_at_its_middle_and_said() {
        let tube = |params: &[(&str, &str)]| Part {
            id: "EL34".to_owned(),
            kind: "pentode".to_owned(),
            params: params
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            ..Part::default()
        };
        let ranged = point(&tube(&[
            ("point_plate", "250"),
            ("point_screen", "265"),
            ("point_grid_min", "-13.5"),
            ("point_grid_max", "-10"),
        ]))
        .unwrap();
        assert_eq!(ranged.grid, -11.75);
        assert_eq!(ranged.grid_range, Some((-13.5, -10.0)));
        assert_eq!(
            ranged.grid_said(),
            "-11.8 V on its grid (the middle, which is our choice, of the -13.5 V to -10.0 V \
             its record states)"
        );
        let stated = point(&tube(&[
            ("point_plate", "250"),
            ("point_screen", "265"),
            ("point_grid", "-12"),
            ("point_grid_min", "-13.5"),
            ("point_grid_max", "-10"),
        ]))
        .unwrap();
        assert_eq!((stated.grid, stated.grid_range), (-12.0, None));
        assert_eq!(stated.grid_said(), "-12.0 V on its grid");
        // One end alone is no range.
        assert!(
            point(&tube(&[
                ("point_plate", "250"),
                ("point_screen", "265"),
                ("point_grid_min", "-13.5"),
            ]))
            .unwrap_err()
            .contains("`point_grid` is missing")
        );
    }
}
