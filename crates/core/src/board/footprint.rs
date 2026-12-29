//! Footprints: what a part is on a board.
//!
//! A footprint is pads, the room the part takes (its courtyard) and a few
//! lines of its outline. The ones that come with the app are made here,
//! from the usual dimensions of each package; a board may add its own,
//! read from a KiCad footprint file (`kicad.rs`).
//!
//! Lengths are whole micrometres. X grows to the right and Y downwards,
//! as on the screen; a footprint is drawn seen from the side its part is
//! on.
//!
//! A footprint's pads are numbered as the package's are. Which pin of a
//! component is on which pad is the part's business, not the package's
//! (a BC549 and a 2N3904 are both TO-92 and differ): [`pads_of`] works it
//! out from the kind, the package and the part's `pinout`.

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::bom::{POWER_MARGIN, VOLTAGE_MARGIN};
use crate::circuit::{Unit, parse_quantity};
use crate::parts::Part;

/// Micrometres of a length in millimetres.
pub fn mm(length: f64) -> i32 {
    (length * 1000.0).round() as i32
}

/// A length as it is said: `2.54 mm`, `10 mm`.
pub fn said(length: i32) -> String {
    let text = format!("{:.3}", f64::from(length) / 1000.0);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} mm")
}

pub const PAD_SHAPES: [&str; 3] = ["round", "rect", "oval"];

/// A place where a lead is soldered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pad {
    /// The package's own number or name for it: `1`, `2`, `K`.
    pub name: String,
    pub at: [i32; 2],
    /// One of [`PAD_SHAPES`].
    pub shape: String,
    /// Across and down.
    pub size: [i32; 2],
    /// The hole's diameter; none for a pad that is on the surface only.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub drill: i32,
}

fn is_zero(value: &i32) -> bool {
    *value == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Footprint {
    pub name: String,
    /// What it is for, in a line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    pub pads: Vec<Pad>,
    /// The room the part takes, that no other part's may overlap: left,
    /// top, right, bottom.
    pub courtyard: [i32; 4],
    /// The outline printed on the board: each `x1, y1, x2, y2`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<[i32; 4]>,
    /// And its circles: each `x, y, radius`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub circles: Vec<[i32; 3]>,
    /// Holes with no copper, for mounting: each `x, y, diameter`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<[i32; 3]>,
    /// Where it comes through a panel, for a control or a lamp that is
    /// mounted on the board: `x, y` of its shaft or lens and the diameter
    /// of the hole it needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<[i32; 3]>,
    /// Where it came from, for one that did not come with the app.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// The licence it was given under, as its source states it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub licence: String,
}

/// What is wrong with a footprint's name, if anything.
pub fn name_problem(name: &str) -> Option<String> {
    let fine = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'));
    (!fine).then(|| {
        format!(
            "`{name}` is not a name for a footprint: letters, digits, `_`, `-`, `.` and `+`, at \
             most 64"
        )
    })
}

/// The largest a footprint may be in any direction: 400 mm.
const FARTHEST: i32 = 400_000;

/// Whether a footprint of this name is pads for the wires of something
/// that is not on the board: the `WIRE-n` ones.
pub fn on_wires(name: &str) -> bool {
    name.strip_prefix("WIRE-")
        .is_some_and(|pads| pads.parse::<u8>().is_ok_and(|pads| pads > 1))
}

impl Footprint {
    /// What is wrong with it, if anything.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        problems.extend(name_problem(&self.name));
        if self.pads.is_empty() {
            problems.push("it has no pads".to_owned());
        }
        if self.pads.len() > 256 {
            problems.push(format!("it has {} pads; at most 256", self.pads.len()));
        }
        let near = |value: i32| value.abs() <= FARTHEST;
        for pad in &self.pads {
            let name = &pad.name;
            if name.is_empty()
                || name.len() > 8
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '_'))
            {
                problems.push(format!(
                    "`{name}` is not a name for a pad: letters, digits, `+`, `-` and `_`, at \
                     most 8"
                ));
            }
            if !PAD_SHAPES.contains(&pad.shape.as_str()) {
                problems.push(format!(
                    "pad {name}: `{}` is not a shape; one of {}",
                    pad.shape,
                    PAD_SHAPES.join(", ")
                ));
            }
            if pad.size.iter().any(|&side| side <= 0 || !near(side)) {
                problems.push(format!("pad {name}: its size is not a size"));
            } else if pad.drill < 0 || pad.drill >= pad.size[0].min(pad.size[1]) {
                problems.push(format!(
                    "pad {name}: a hole of {} leaves no copper around it in a pad of {}",
                    said(pad.drill),
                    said(pad.size[0].min(pad.size[1]))
                ));
            }
            if !pad.at.iter().all(|&value| near(value)) {
                problems.push(format!(
                    "pad {name}: it is farther than 400 mm from the middle"
                ));
            }
        }
        let [left, top, right, bottom] = self.courtyard;
        if left >= right || top >= bottom || !self.courtyard.iter().all(|&value| near(value)) {
            problems.push(
                "its courtyard is not a rectangle: left, top, right, bottom, in that order"
                    .to_owned(),
            );
        }
        if self.lines.len() + self.circles.len() > 2000 {
            problems.push("it has more than 2000 lines and circles".to_owned());
        }
        if !self.lines.iter().flatten().all(|&value| near(value))
            || !self.circles.iter().flatten().all(|&value| near(value))
            || self.circles.iter().any(|circle| circle[2] <= 0)
        {
            problems.push("one of its lines or circles is not on the board".to_owned());
        }
        if self
            .holes
            .iter()
            .any(|hole| hole[2] <= 0 || !hole.iter().all(|&value| near(value)))
        {
            problems.push("one of its holes is not a hole".to_owned());
        }
        if self
            .panel
            .is_some_and(|panel| panel[2] <= 0 || !panel.iter().all(|&value| near(value)))
        {
            problems.push(
                "where it comes through a panel is `x, y` and the hole's diameter".to_owned(),
            );
        }
        if self.about.len() > 200 || self.source.len() > 500 || self.licence.len() > 200 {
            problems.push("what it says of itself is too long".to_owned());
        }
        problems
    }

    /// The pads called `name`: a package may have several joined inside.
    pub fn pads_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Pad> {
        self.pads.iter().filter(move |pad| pad.name == name)
    }

    /// Whether it has a pad called `name`.
    pub fn has_pad(&self, name: &str) -> bool {
        self.pads_named(name).next().is_some()
    }

    /// The names of its pads, each once, in their order.
    pub fn pad_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for pad in &self.pads {
            if !names.contains(&pad.name.as_str()) {
                names.push(&pad.name);
            }
        }
        names
    }

    /// One line about it: its name, its pads, its size, what it is for.
    pub fn line(&self) -> String {
        let [left, top, right, bottom] = self.courtyard;
        let pads = self.pad_names().len();
        format!(
            "{}: {pads} pad{}, {} by {}{}",
            self.name,
            if pads == 1 { "" } else { "s" },
            said(right - left).trim_end_matches(" mm"),
            said(bottom - top),
            if self.about.is_empty() {
                String::new()
            } else {
                format!("; {}", self.about)
            }
        )
    }
}

// The footprints that come with the app.

struct Make {
    footprint: Footprint,
    /// The part's body and whatever else takes room, for the courtyard.
    room: [i32; 4],
}

impl Make {
    fn new(name: &str, about: &str) -> Self {
        Self {
            footprint: Footprint {
                name: name.to_owned(),
                about: about.to_owned(),
                pads: Vec::new(),
                courtyard: [0; 4],
                lines: Vec::new(),
                circles: Vec::new(),
                holes: Vec::new(),
                panel: None,
                source: String::new(),
                licence: String::new(),
            },
            room: [i32::MAX, i32::MAX, i32::MIN, i32::MIN],
        }
    }

    fn takes(&mut self, left: i32, top: i32, right: i32, bottom: i32) {
        self.room = [
            self.room[0].min(left),
            self.room[1].min(top),
            self.room[2].max(right),
            self.room[3].max(bottom),
        ];
    }

    /// A round pad with a hole, or a square one for the first.
    fn pad(mut self, name: &str, x: f64, y: f64, size: f64, drill: f64) -> Self {
        let first = self.footprint.pads.is_empty();
        let (x, y, size) = (mm(x), mm(y), mm(size));
        self.footprint.pads.push(Pad {
            name: name.to_owned(),
            at: [x, y],
            shape: if first { "rect" } else { "round" }.to_owned(),
            size: [size, size],
            drill: mm(drill),
        });
        self.takes(x - size / 2, y - size / 2, x + size / 2, y + size / 2);
        self
    }

    fn line(mut self, x1: f64, y1: f64, x2: f64, y2: f64) -> Self {
        let line = [mm(x1), mm(y1), mm(x2), mm(y2)];
        self.footprint.lines.push(line);
        self.takes(
            line[0].min(line[2]),
            line[1].min(line[3]),
            line[0].max(line[2]),
            line[1].max(line[3]),
        );
        self
    }

    /// Where its shaft or lens comes through a panel, and the hole for it.
    fn panel(mut self, x: f64, y: f64, hole: f64) -> Self {
        self.footprint.panel = Some([mm(x), mm(y), mm(hole)]);
        self
    }

    /// A rectangle about the middle, shifted by `x`, `y`.
    fn body(self, x: f64, y: f64, width: f64, height: f64) -> Self {
        let (l, t, r, b) = (
            x - width / 2.0,
            y - height / 2.0,
            x + width / 2.0,
            y + height / 2.0,
        );
        self.line(l, t, r, t)
            .line(r, t, r, b)
            .line(r, b, l, b)
            .line(l, b, l, t)
    }

    fn circle(mut self, x: f64, y: f64, radius: f64) -> Self {
        let (x, y, radius) = (mm(x), mm(y), mm(radius));
        self.footprint.circles.push([x, y, radius]);
        self.takes(x - radius, y - radius, x + radius, y + radius);
        self
    }

    /// The footprint, with a quarter of a millimetre around what it takes.
    fn done(mut self) -> Footprint {
        const AROUND: i32 = 250;
        self.footprint.courtyard = [
            self.room[0] - AROUND,
            self.room[1] - AROUND,
            self.room[2] + AROUND,
            self.room[3] + AROUND,
        ];
        self.footprint
    }
}

/// A part lying down with a lead at each end.
fn axial(name: &str, about: &str, pitch: f64, length: f64, width: f64, drill: f64) -> Footprint {
    let (half, pad) = (pitch / 2.0, drill * 2.0 + 0.2);
    Make::new(name, about)
        .pad("1", -half, 0.0, pad, drill)
        .pad("2", half, 0.0, pad, drill)
        .body(0.0, 0.0, length, width)
        .line(-half + pad / 2.0, 0.0, -length / 2.0, 0.0)
        .line(length / 2.0, 0.0, half - pad / 2.0, 0.0)
        .done()
}

/// A diode: axial, with its band at pad 1, the cathode.
fn diode(name: &str, about: &str, pitch: f64, length: f64, width: f64, drill: f64) -> Footprint {
    let band = -length / 2.0 + length * 0.2;
    let mut made = axial(name, about, pitch, length, width, drill);
    made.lines
        .push([mm(band), mm(-width / 2.0), mm(band), mm(width / 2.0)]);
    made
}

/// A box on two leads: a film capacitor.
fn boxed(name: &str, about: &str, pitch: f64, length: f64, width: f64) -> Footprint {
    let drill = if pitch > 12.0 { 1.0 } else { 0.8 };
    Make::new(name, about)
        .pad("1", -pitch / 2.0, 0.0, drill * 2.0 + 0.2, drill)
        .pad("2", pitch / 2.0, 0.0, drill * 2.0 + 0.2, drill)
        .body(0.0, 0.0, length, width)
        .done()
}

/// A can standing on two leads: an electrolytic capacitor, pad 1 its
/// positive lead.
fn can(name: &str, about: &str, diameter: f64, pitch: f64) -> Footprint {
    let drill = if diameter >= 20.0 {
        2.0
    } else if diameter >= 10.0 {
        1.0
    } else {
        0.8
    };
    let radius = diameter / 2.0;
    Make::new(name, about)
        .pad("1", -pitch / 2.0, 0.0, drill * 2.0 + 0.2, drill)
        .pad("2", pitch / 2.0, 0.0, drill * 2.0 + 0.2, drill)
        .circle(0.0, 0.0, radius)
        // The plus, beside the positive lead.
        .line(
            -radius * 0.85,
            -radius * 0.45,
            -radius * 0.55,
            -radius * 0.45,
        )
        .line(-radius * 0.7, -radius * 0.6, -radius * 0.7, -radius * 0.3)
        .done()
}

/// Leads in a row.
fn row(name: &str, about: &str, pads: usize, pitch: f64, size: f64, drill: f64) -> Make {
    let first = -pitch * (pads as f64 - 1.0) / 2.0;
    (0..pads).fold(Make::new(name, about), |made, index| {
        made.pad(
            &(index + 1).to_string(),
            first + pitch * index as f64,
            0.0,
            size,
            drill,
        )
    })
}

/// Two rows of pins, numbered down one side and back up the other.
fn dip(pins: usize) -> Footprint {
    let (pitch, across, each) = (2.54, 7.62, pins / 2);
    let top = -pitch * (each as f64 - 1.0) / 2.0;
    let mut made = Make::new(
        &format!("DIP-{pins}"),
        "a dual in-line package, or its socket",
    );
    for index in 0..pins {
        let (x, y) = if index < each {
            (-across / 2.0, top + pitch * index as f64)
        } else {
            (across / 2.0, top + pitch * (pins - 1 - index) as f64)
        };
        made = made.pad(&(index + 1).to_string(), x, y, 1.6, 0.8);
    }
    let (half, tall) = (across / 2.0 - 1.3, pitch * each as f64 / 2.0);
    made.line(-half, -tall, half, -tall)
        .line(half, -tall, half, tall)
        .line(half, tall, -half, tall)
        .line(-half, tall, -half, -tall)
        // The notch at pin 1's end.
        .line(-0.8, -tall, -0.8, -tall + 0.8)
        .line(-0.8, -tall + 0.8, 0.8, -tall + 0.8)
        .line(0.8, -tall + 0.8, 0.8, -tall)
        .done()
}

/// A tube's socket: pins on a circle, numbered counter-clockwise seen
/// from above, starting after the gap, which is at the bottom.
fn socket(
    name: &str,
    about: &str,
    pins: usize,
    places: usize,
    circle: f64,
    body: f64,
) -> Footprint {
    let step = 2.0 * PI / places as f64;
    // With as many places as pins the gap is no place of its own: the key
    // lies between the last pin and the first.
    let lead = if places == pins { step / 2.0 } else { step };
    let radius = circle / 2.0;
    let mut made = Make::new(name, about);
    for index in 0..pins {
        let angle = lead + step * index as f64;
        made = made.pad(
            &(index + 1).to_string(),
            radius * angle.sin(),
            radius * angle.cos(),
            2.4,
            1.3,
        );
    }
    made.circle(0.0, 0.0, body / 2.0)
        .line(0.0, body / 2.0 - 1.5, 0.0, body / 2.0)
        .done()
}

fn made() -> Vec<Footprint> {
    let mut all = Vec::new();
    for (pitch, about, length, width, drill) in [
        (7.62, "an eighth-watt resistor", 3.6, 1.8, 0.7),
        (10.16, "a quarter-watt resistor", 6.3, 2.5, 0.8),
        (12.7, "a half-watt resistor", 9.0, 3.2, 0.8),
        (15.24, "a one-watt resistor", 11.0, 4.5, 1.0),
        (20.32, "a two-watt resistor", 15.0, 5.0, 1.0),
        (25.4, "a three-watt resistor", 17.0, 6.0, 1.0),
        (30.48, "a five-watt resistor", 24.0, 8.0, 1.2),
    ] {
        all.push(axial(
            &format!("AXIAL-{pitch}"),
            &format!("{about}, lying down, its leads {pitch} mm apart"),
            pitch,
            length,
            width,
            drill,
        ));
    }
    for (name, about, pitch, length, width, drill) in [
        (
            "DO-35",
            "a small glass diode; pad 1 is the cathode",
            7.62,
            4.0,
            1.9,
            0.8,
        ),
        (
            "DO-41",
            "a one-ampere diode; pad 1 is the cathode",
            10.16,
            5.2,
            2.7,
            0.9,
        ),
        (
            "DO-7",
            "an old glass diode; pad 1 is the cathode",
            12.7,
            7.6,
            2.5,
            0.8,
        ),
        (
            "DO-201",
            "a three-ampere diode; pad 1 is the cathode",
            15.24,
            9.5,
            5.3,
            1.3,
        ),
    ] {
        all.push(diode(name, about, pitch, length, width, drill));
    }
    for diameter in [3.0, 5.0] {
        all.push(
            Make::new(
                &format!("LED-{diameter}"),
                &format!("a {diameter} mm LED; pad 1 is the cathode, at the flat"),
            )
            .pad("1", -1.27, 0.0, 1.7, 0.9)
            .pad("2", 1.27, 0.0, 1.7, 0.9)
            .circle(0.0, 0.0, diameter / 2.0 + 0.4)
            .line(
                -diameter / 2.0 - 0.4,
                -diameter / 4.0,
                -diameter / 2.0 - 0.4,
                diameter / 4.0,
            )
            .panel(0.0, 0.0, diameter + 0.2)
            .done(),
        );
    }
    for (name, about, pitch, length, width) in [
        ("DISC-2.5", "a small ceramic capacitor", 2.54, 4.5, 2.5),
        ("DISC-5", "a ceramic disc capacitor", 5.08, 7.5, 3.0),
        (
            "BOX-5",
            "a film capacitor in a box, 5 mm between its leads",
            5.08,
            7.2,
            3.5,
        ),
        (
            "BOX-7.5",
            "a film capacitor in a box, 7.5 mm between its leads",
            7.5,
            10.0,
            4.5,
        ),
        (
            "BOX-10",
            "a film capacitor in a box, 10 mm between its leads",
            10.0,
            13.0,
            5.5,
        ),
        (
            "BOX-15",
            "a film capacitor in a box, 15 mm between its leads",
            15.0,
            18.0,
            7.5,
        ),
        (
            "BOX-22.5",
            "a film capacitor in a box, 22.5 mm between its leads",
            22.5,
            26.5,
            10.5,
        ),
        (
            "BOX-27.5",
            "a film capacitor in a box, 27.5 mm between its leads",
            27.5,
            31.5,
            13.5,
        ),
    ] {
        all.push(boxed(name, about, pitch, length, width));
    }
    for (diameter, pitch) in [
        (5.0, 2.0),
        (6.3, 2.5),
        (8.0, 3.5),
        (10.0, 5.0),
        (12.5, 5.0),
        (16.0, 7.5),
        (18.0, 7.5),
        (22.0, 10.0),
        (30.0, 10.0),
        (35.0, 10.0),
    ] {
        all.push(can(
            &format!("RADIAL-{diameter}"),
            &format!(
                "an electrolytic capacitor {diameter} mm across, {pitch} mm between its leads; \
                 pad 1 is the positive"
            ),
            diameter,
            pitch,
        ));
    }
    all.push(
        row(
            "TO-92",
            "a small transistor, its leads spread to 2.54 mm; pads 1 to 3 from the left, the \
             flat facing you",
            3,
            2.54,
            1.5,
            0.8,
        )
        .line(-2.4, 1.6, 2.4, 1.6)
        .line(-2.4, 1.6, -2.4, -0.6)
        .line(2.4, 1.6, 2.4, -0.6)
        .line(-2.4, -0.6, -1.2, -2.0)
        .line(2.4, -0.6, 1.2, -2.0)
        .line(-1.2, -2.0, 1.2, -2.0)
        .done(),
    );
    all.push(
        row(
            "TO-126",
            "a medium-power transistor standing up; pads 1 to 3 from the left, the label \
             facing you",
            3,
            2.54,
            1.7,
            0.9,
        )
        .body(0.0, -0.4, 8.0, 3.3)
        .done(),
    );
    all.push(
        row(
            "TO-220",
            "a power transistor or regulator standing up; pads 1 to 3 from the left, the label \
             facing you, the tab behind",
            3,
            2.54,
            1.9,
            1.1,
        )
        .body(0.0, -1.0, 10.4, 4.6)
        .line(-5.2, -2.1, 5.2, -2.1)
        .done(),
    );
    all.push(
        row(
            "TO-247",
            "a large power transistor standing up; pads 1 to 3 from the left, the label facing \
             you",
            3,
            5.45,
            2.8,
            1.5,
        )
        .body(0.0, -0.6, 16.0, 5.2)
        .line(-8.0, -2.2, 8.0, -2.2)
        .done(),
    );
    all.push(
        // The two leads lie across the case, 1.8 mm to one side of its
        // middle; the case itself is the third connection, through its
        // two mounting screws.
        Make::new(
            "TO-3",
            "a power transistor in a metal can on the board; pads 1 and 2 are its leads, pad 3 \
             its case, at the two screws",
        )
        .pad("1", -1.815, -5.46, 2.6, 1.3)
        .pad("2", -1.815, 5.46, 2.6, 1.3)
        .pad("3", -15.075, 0.0, 7.0, 4.2)
        .pad("3", 15.075, 0.0, 7.0, 4.2)
        .circle(0.0, 0.0, 12.9)
        .line(-19.5, 0.0, -12.9, 0.0)
        .line(12.9, 0.0, 19.5, 0.0)
        .done(),
    );
    all.extend([dip(8), dip(14), dip(16)]);
    all.push(socket(
        "NOVAL",
        "a nine-pin tube socket (B9A); pins counter-clockwise from the gap, seen from above",
        9,
        10,
        11.9,
        22.0,
    ));
    all.push(socket(
        "OCTAL",
        "an eight-pin tube socket; pins counter-clockwise from the key, seen from above",
        8,
        8,
        17.45,
        32.0,
    ));
    all.push(
        row(
            "POT-16",
            "a 16 mm potentiometer with pins for the board; pads 1 to 3 from the left, the \
             shaft towards you",
            3,
            5.0,
            2.4,
            1.3,
        )
        .body(0.0, -7.5, 17.0, 12.0)
        .panel(0.0, -7.5, 7.5)
        .done(),
    );
    all.push(
        row(
            "POT-9",
            "a 9 mm potentiometer standing on the board; pads 1 to 3 from the left, and its \
             two lugs",
            3,
            2.5,
            1.7,
            1.0,
        )
        .pad("M", -4.4, -7.0, 2.8, 1.8)
        .pad("M", 4.4, -7.0, 2.8, 1.8)
        .body(0.0, -6.5, 9.8, 11.0)
        .panel(0.0, -6.5, 7.2)
        .done(),
    );
    all.push(
        Make::new(
            "TRIM-3362",
            "a square single-turn trimmer; pad 2 is the wiper",
        )
        .pad("1", -2.54, 0.0, 1.6, 0.8)
        .pad("2", 0.0, -2.54, 1.6, 0.8)
        .pad("3", 2.54, 0.0, 1.6, 0.8)
        .body(0.0, -1.27, 7.0, 7.0)
        .done(),
    );
    all.push(
        row(
            "TOGGLE-3",
            "a miniature toggle switch; pad 2 is the common",
            3,
            4.7,
            2.6,
            1.6,
        )
        .body(0.0, 0.0, 13.2, 8.0)
        .panel(0.0, 0.0, 6.2)
        .done(),
    );
    all.push(
        Make::new(
            "CHOKE-8",
            "a small inductor standing up, 5 mm between its leads",
        )
        .pad("1", -2.5, 0.0, 1.8, 0.9)
        .pad("2", 2.5, 0.0, 1.8, 0.9)
        .circle(0.0, 0.0, 4.2)
        .done(),
    );
    for pads in 1..=6 {
        all.push(
            row(
                &format!("WIRE-{pads}"),
                if pads == 1 {
                    "a pad for a wire that leaves the board"
                } else {
                    "pads for the wires of something that is not on the board, 5.08 mm apart"
                },
                pads,
                5.08,
                2.6,
                1.3,
            )
            .done(),
        );
    }
    all
}

/// The footprints that come with the app.
pub fn shipped() -> &'static [Footprint] {
    static ALL: OnceLock<Vec<Footprint>> = OnceLock::new();
    ALL.get_or_init(made)
}

/// The one of them called `name`, whatever its case.
pub fn shipped_named(name: &str) -> Option<&'static Footprint> {
    shipped()
        .iter()
        .find(|footprint| footprint.name.eq_ignore_ascii_case(name))
}

/// The footprint a package's name means, as a part's record writes it
/// (`TO-92`, `noval B9A`, `DIP-8`, `16 mm, solder lugs or PCB`), where
/// that says enough. `axial` and `radial` do not: the rating decides.
pub fn of_package(kind: &str, package: &str) -> Option<&'static str> {
    let words = package.trim().to_lowercase();
    let first = words
        .split(|c: char| c == ',' || c.is_whitespace())
        .next()
        .unwrap_or_default();
    if let Some(found) = shipped_named(first) {
        return Some(&found.name);
    }
    match (kind, first) {
        (_, "noval") => Some("NOVAL"),
        (_, "octal") => Some("OCTAL"),
        ("potentiometer", "16") => Some("POT-16"),
        ("potentiometer", "9") => Some("POT-9"),
        ("led", "5") => Some("LED-5"),
        ("led", "3") => Some("LED-3"),
        _ => None,
    }
}

/// What a run at rest found of a component, where one was given: the
/// most voltage across it and what it dissipates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Seen {
    pub volts: Option<f64>,
    pub watts: Option<f64>,
}

/// What is known of a component when a footprint is chosen for it.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    pub kind: &'a str,
    pub value: Option<&'a str>,
    /// Its part's record, if it names one the catalogue has.
    pub part: Option<&'a Part>,
    /// How many of the circuit's components are in its case.
    pub sections: usize,
    /// How many pins it has connected in the circuit.
    pub pins: usize,
    /// The most voltage the circuit's supplies give, for want of a
    /// rating and of a run.
    pub supply: f64,
    /// What the circuit's run at rest found of it; nothing where no run
    /// was given.
    pub seen: Seen,
}

/// What a footprint's size was chosen by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum By {
    /// Its part's record: its package, or a rating.
    Record,
    /// What the run at rest found, with the bill of materials' room: so
    /// many volts or watts.
    Run(f64, &'static str),
    /// The run at rest asks no more of it than the least of its kind,
    /// which is so many volts or watts.
    Least(f64, &'static str),
    /// Neither says: the usual, ours, which takes it to stand so much.
    Usual(f64, &'static str),
    /// Its kind alone: nothing about it grows with a rating.
    Kind,
}

/// The least a resistor is taken to dissipate, and a small transistor's
/// case to stand in free air: the usual quarter-watt part and the usual
/// TO-92, ours, where no record and no run says more.
pub const USUAL_WATTS: f64 = 0.25;
/// The least voltage a can and a film capacitor are taken to be for:
/// the least such parts are commonly sold for, ours.
pub const USUAL_CAN_VOLTS: f64 = 16.0;
pub const USUAL_FILM_VOLTS: f64 = 63.0;
/// What a transistor's case stands in free air with no heatsink, as
/// such cases are usually rated, ours: a TO-92, a TO-126, and above
/// that a TO-220, which takes a heatsink.
const TO_92_WATTS: f64 = 0.625;
const TO_126_WATTS: f64 = 1.25;

/// The footprint a component gets when nothing says which, and what its
/// size was chosen by: its part's package where the record names one,
/// or the usual for its kind and what it must stand. That is its part's
/// rating; where no record says, what the run at rest found with the
/// room the bill of materials gives it (`bom::VOLTAGE_MARGIN`,
/// `bom::POWER_MARGIN`); and where there is no run either, a usual of
/// ours. None for what is no part of a board.
pub fn chosen(wanted: &Wanted<'_>) -> Option<(&'static str, By)> {
    let Wanted {
        kind,
        part,
        supply,
        seen,
        ..
    } = *wanted;
    if let Some(found) = part
        .and_then(|part| part.params.get("package"))
        .and_then(|package| of_package(kind, package))
    {
        return Some((found, By::Record));
    }
    let rated = |name: &str| part.and_then(|part| part.number(name));
    // A working voltage: the record's, or what the run found with room,
    // or half again what the supplies give; never under the least such
    // a part is sold for.
    let volts = |least: f64| -> (f64, By) {
        if let Some(rated) = rated("voltage") {
            return (rated.max(least), By::Record);
        }
        match seen.volts.filter(|volts| volts.is_finite()) {
            Some(volts) => {
                let needs = volts.abs() * VOLTAGE_MARGIN;
                if needs > least {
                    (needs, By::Run(needs, "V"))
                } else {
                    (least, By::Least(least, "V"))
                }
            }
            None => {
                let takes = (supply * 1.5).max(least);
                (takes, By::Usual(takes, "V"))
            }
        }
    };
    let watts = |least: f64| -> (f64, By) {
        if let Some(rated) = rated("power") {
            return (rated, By::Record);
        }
        match seen.watts.filter(|watts| watts.is_finite()) {
            Some(watts) => {
                let needs = watts.abs() * POWER_MARGIN;
                if needs > least {
                    (needs, By::Run(needs, "W"))
                } else {
                    (least, By::Least(least, "W"))
                }
            }
            None => (least, By::Usual(least, "W")),
        }
    };
    let farads = || {
        wanted
            .value
            .and_then(|value| parse_quantity(value, Unit::Farad))
    };
    Some(match kind {
        "resistor" => {
            let (watts, by) = watts(USUAL_WATTS);
            let footprint = match watts {
                watts if watts <= 0.125 => "AXIAL-7.62",
                watts if watts <= 0.25 => "AXIAL-10.16",
                watts if watts <= 0.5 => "AXIAL-12.7",
                watts if watts <= 1.0 => "AXIAL-15.24",
                watts if watts <= 2.0 => "AXIAL-20.32",
                watts if watts <= 3.0 => "AXIAL-25.4",
                _ => "AXIAL-30.48",
            };
            (footprint, by)
        }
        "capacitor" | "capacitor_polarized" => {
            let farads = farads().unwrap_or(100e-9);
            if kind == "capacitor_polarized" || farads > 2.2e-6 {
                // An electrolytic's can grows with what it stores:
                // microfarads times volts.
                let (volts, by) = volts(USUAL_CAN_VOLTS);
                let footprint = match farads * 1e6 * volts {
                    cv if cv <= 250.0 => "RADIAL-5",
                    cv if cv <= 1000.0 => "RADIAL-6.3",
                    cv if cv <= 4000.0 => "RADIAL-8",
                    cv if cv <= 12e3 => "RADIAL-10",
                    cv if cv <= 30e3 => "RADIAL-12.5",
                    cv if cv <= 80e3 => "RADIAL-16",
                    cv if cv <= 150e3 => "RADIAL-18",
                    cv if cv <= 300e3 => "RADIAL-22",
                    cv if cv <= 600e3 => "RADIAL-30",
                    _ => "RADIAL-35",
                };
                (footprint, by)
            } else {
                let (volts, by) = volts(USUAL_FILM_VOLTS);
                if farads <= 1e-9 && volts <= 100.0 {
                    ("DISC-2.5", by)
                } else {
                    // A film capacitor's box grows with its energy:
                    // microfarads times volts squared.
                    let footprint = match farads * 1e6 * volts * volts {
                        cvv if cvv <= 5e3 => "BOX-5",
                        cvv if cvv <= 8e3 => "BOX-7.5",
                        cvv if cvv <= 20e3 => "BOX-10",
                        cvv if cvv <= 60e3 => "BOX-15",
                        cvv if cvv <= 250e3 => "BOX-22.5",
                        _ => "BOX-27.5",
                    };
                    (footprint, by)
                }
            }
        }
        "inductor" => {
            let henries = wanted
                .value
                .and_then(|value| parse_quantity(value, Unit::Henry));
            // A choke of a tenth of a henry or more is iron, and bolted
            // to the chassis: the board has its two wires.
            if henries.is_some_and(|henries| henries >= 0.1) {
                ("WIRE-2", By::Kind)
            } else {
                ("CHOKE-8", By::Kind)
            }
        }
        // A transformer is not on the board: a pad for each of its wires.
        "transformer" => (
            match wanted.pins {
                0..=4 => "WIRE-4",
                5 => "WIRE-5",
                _ => "WIRE-6",
            },
            By::Kind,
        ),
        "diode" | "zener" => ("DO-35", By::Kind),
        "led" => ("LED-5", By::Kind),
        "npn" | "pnp" | "jfet_n" | "jfet_p" | "mosfet_n" | "mosfet_p" => {
            // The case by what it dissipates: a record with a package
            // was taken above, so only a run says more than the usual.
            let (watts, by) = match seen.watts.filter(|watts| watts.is_finite()) {
                Some(watts) => {
                    let needs = watts.abs() * POWER_MARGIN;
                    if needs > TO_92_WATTS {
                        (needs, By::Run(needs, "W"))
                    } else {
                        (TO_92_WATTS, By::Least(TO_92_WATTS, "W"))
                    }
                }
                None => (TO_92_WATTS, By::Usual(TO_92_WATTS, "W")),
            };
            let footprint = match watts {
                watts if watts <= TO_92_WATTS => "TO-92",
                watts if watts <= TO_126_WATTS => "TO-126",
                _ => "TO-220",
            };
            (footprint, by)
        }
        "opamp" if wanted.sections > 2 => ("DIP-14", By::Kind),
        "opamp" => ("DIP-8", By::Kind),
        "triode" => ("NOVAL", By::Kind),
        "pentode" | "rectifier_tube" => ("OCTAL", By::Kind),
        "potentiometer" => ("POT-16", By::Kind),
        "trimmer" => ("TRIM-3362", By::Kind),
        "switch_spst" | "switch_spdt" => ("TOGGLE-3", By::Kind),
        _ => return None,
    })
}

/// The footprint a component gets when nothing says which: see
/// [`chosen`].
pub fn usual(wanted: &Wanted<'_>) -> Option<&'static str> {
    chosen(wanted).map(|(footprint, _)| footprint)
}

// Which pin is on which pad.

/// One of the circuit's components that share a case: its section letter
/// (`a` of `V1a`), if it has one, and the pins it has.
#[derive(Debug, Clone)]
pub struct Section<'a> {
    pub reference: &'a str,
    pub letter: Option<char>,
    pub kind: &'a str,
    pub pins: Vec<&'a str>,
}

/// The pads each pin of a device is on: by component reference and pin.
pub type PinPads = BTreeMap<(String, String), Vec<String>>;

/// A transistor's pins by the letters a pinout is written in.
fn lettered(kind: &str, letter: char) -> Option<&'static str> {
    Some(match (kind, letter.to_ascii_uppercase()) {
        ("npn" | "pnp", 'E') => "e",
        ("npn" | "pnp", 'B') => "b",
        ("npn" | "pnp", 'C') => "c",
        ("jfet_n" | "jfet_p" | "mosfet_n" | "mosfet_p", 'D') => "d",
        ("jfet_n" | "jfet_p" | "mosfet_n" | "mosfet_p", 'G') => "g",
        ("jfet_n" | "jfet_p" | "mosfet_n" | "mosfet_p", 'S') => "s",
        _ => return None,
    })
}

/// The order of a transistor's leads where no part says: the commonest
/// for the package. A part's record should say (`pinout`).
fn usual_letters(kind: &str, footprint: &str) -> Option<&'static str> {
    let bipolar = matches!(kind, "npn" | "pnp");
    let junction = matches!(kind, "jfet_n" | "jfet_p");
    Some(match footprint {
        "TO-92" if bipolar => "EBC",
        "TO-92" if junction => "DSG",
        "TO-92" => "DGS",
        "TO-126" if bipolar => "ECB",
        "TO-220" | "TO-247" if bipolar => "BCE",
        "TO-220" | "TO-247" if !junction => "GDS",
        // The can's two leads and then its case.
        "TO-3" if bipolar => "BEC",
        "TO-3" if !junction => "GSD",
        _ => return None,
    })
}

/// The pads of a tube's or an op-amp's pins, where the package and the
/// kind settle it: `(section, pin, pads)`.
type Basing = &'static [(Option<char>, &'static str, &'static [&'static str])];

const A: Option<char> = Some('a');
const B: Option<char> = Some('b');
const C: Option<char> = Some('c');
const D: Option<char> = Some('d');

const SINGLE_OPAMP: Basing = &[
    (None, "-", &["2"]),
    (None, "+", &["3"]),
    (None, "v-", &["4"]),
    (None, "out", &["6"]),
    (None, "v+", &["7"]),
];
const DUAL_OPAMP: Basing = &[
    (A, "out", &["1"]),
    (A, "-", &["2"]),
    (A, "+", &["3"]),
    (B, "+", &["5"]),
    (B, "-", &["6"]),
    (B, "out", &["7"]),
    (None, "v-", &["4"]),
    (None, "v+", &["8"]),
];
const QUAD_OPAMP: Basing = &[
    (A, "out", &["1"]),
    (A, "-", &["2"]),
    (A, "+", &["3"]),
    (B, "+", &["5"]),
    (B, "-", &["6"]),
    (B, "out", &["7"]),
    (C, "out", &["8"]),
    (C, "-", &["9"]),
    (C, "+", &["10"]),
    (D, "+", &["12"]),
    (D, "-", &["13"]),
    (D, "out", &["14"]),
    (None, "v+", &["4"]),
    (None, "v-", &["11"]),
];
/// The twin triodes on nine pins (12AX7, 12AT7, 12AU7), their heaters in
/// parallel for 6.3 V: pins 4 and 5 together, and 9.
const TWIN_TRIODE: Basing = &[
    (A, "p", &["1"]),
    (A, "g", &["2"]),
    (A, "k", &["3"]),
    (B, "p", &["6"]),
    (B, "g", &["7"]),
    (B, "k", &["8"]),
    (None, "h1", &["4", "5"]),
    (None, "h2", &["9"]),
];
/// A power pentode on nine pins (EL84): its third grid is joined to the
/// cathode inside.
const NOVAL_PENTODE: Basing = &[
    (None, "g1", &["2"]),
    (None, "k", &["3"]),
    (None, "g3", &["3"]),
    (None, "h1", &["4"]),
    (None, "h2", &["5"]),
    (None, "p", &["7"]),
    (None, "g2", &["9"]),
];
/// A power tube on eight pins (6V6, 6L6, EL34, KT88).
const OCTAL_PENTODE: Basing = &[
    (None, "g3", &["1"]),
    (None, "h1", &["2"]),
    (None, "p", &["3"]),
    (None, "g2", &["4"]),
    (None, "g1", &["5"]),
    (None, "h2", &["7"]),
    (None, "k", &["8"]),
];
/// A rectifier on eight pins (5Y3, 5U4, 5AR4): the cathode is at the
/// heater's pin 8.
const OCTAL_RECTIFIER: Basing = &[
    (None, "h1", &["2"]),
    (None, "p1", &["4"]),
    (None, "p2", &["6"]),
    (None, "h2", &["8"]),
    (None, "k", &["8"]),
];

fn basing(kind: &str, footprint: &Footprint, sections: usize) -> Option<Basing> {
    let pads = footprint.pad_names().len();
    Some(match (kind, footprint.name.as_str(), pads) {
        ("opamp", _, 8) if sections <= 1 => SINGLE_OPAMP,
        ("opamp", _, 8) => DUAL_OPAMP,
        ("opamp", _, 14) => QUAD_OPAMP,
        ("triode", "NOVAL", _) => TWIN_TRIODE,
        ("pentode", "NOVAL", _) => NOVAL_PENTODE,
        ("pentode", "OCTAL", _) => OCTAL_PENTODE,
        ("rectifier_tube", "OCTAL", _) => OCTAL_RECTIFIER,
        _ => return None,
    })
}

/// A pin and the pads it is on: its section's letter if it is one section's,
/// its name, the pads.
type Row<'a> = (Option<char>, &'a str, Vec<&'a str>);

/// A part's `pinout` written out: `p=1 g=2 k=3`, or with sections,
/// `a.p=1 a.g=2 b.p=6 h1=4/5`: a pin on two pads names both.
fn written(pinout: &str) -> Option<Vec<Row<'_>>> {
    if !pinout.contains('=') {
        return None;
    }
    pinout
        .split([' ', ','])
        .filter(|piece| !piece.is_empty())
        .map(|piece| {
            let (pin, pads) = piece.split_once('=')?;
            let (section, pin) = match pin.split_once('.') {
                Some((letter, pin)) if letter.len() == 1 => (letter.chars().next(), pin),
                _ => (None, pin),
            };
            let pads: Vec<&str> = pads.split('/').collect();
            (!pin.is_empty() && pads.iter().all(|pad| !pad.is_empty()))
                .then_some((section, pin, pads))
        })
        .collect()
}

/// Which pads of `footprint` each pin of a device's components is on.
/// The error says what is not settled, for the list of what is left.
pub fn pads_of(
    sections: &[Section<'_>],
    footprint: &Footprint,
    part: Option<&Part>,
) -> Result<PinPads, String> {
    let mut found = PinPads::new();
    let pinout = part.and_then(|part| part.params.get("pinout"));
    let explicit = pinout.and_then(|pinout| written(pinout));
    let named = |pads: &[&str]| pads.iter().map(|pad| (*pad).to_owned()).collect::<Vec<_>>();
    for section in sections {
        let kind = section.kind;
        let from_table = |table: &[Row<'_>], pin: &str| {
            table
                .iter()
                .find(|(letter, name, _)| {
                    *name == pin && (letter.is_none() || *letter == section.letter)
                })
                .map(|(_, _, pads)| named(pads))
        };
        for pin in &section.pins {
            let pads = if let Some(table) = &explicit {
                from_table(table, pin)
            } else if lettered(kind, 'E').is_some() || lettered(kind, 'D').is_some() {
                // A transistor: the letters of its leads from the left.
                let letters = pinout
                    .map(String::as_str)
                    .or_else(|| usual_letters(kind, &footprint.name));
                letters.and_then(|letters| {
                    letters
                        .chars()
                        .position(|letter| lettered(kind, letter) == Some(pin))
                        .and_then(|place| footprint.pad_names().get(place).copied())
                        .map(|pad| vec![pad.to_owned()])
                })
            } else if let Some(basing) = basing(kind, footprint, sections.len()) {
                let table: Vec<Row<'_>> = basing
                    .iter()
                    .map(|(letter, name, pads)| (*letter, *name, pads.to_vec()))
                    .collect();
                from_table(&table, pin)
            } else {
                // The pins as the kind has them, on the pads in order;
                // but a diode's cathode and a switch's common are where
                // the package has them.
                let pad = match (kind, *pin) {
                    ("diode" | "led" | "zener", "k") => Some("1"),
                    ("diode" | "led" | "zener", "a") => Some("2"),
                    ("capacitor_polarized", "+") => Some("1"),
                    ("capacitor_polarized", "-") => Some("2"),
                    ("switch_spdt", "c") => Some("2"),
                    ("switch_spdt", "1") => Some("1"),
                    ("switch_spdt", "2") => Some("3"),
                    ("transformer", "p1") => Some("1"),
                    ("transformer", "p2") => Some("2"),
                    ("transformer", "s1") => Some("3"),
                    ("transformer", "s2") => Some("4"),
                    ("transformer", "pct") => Some("5"),
                    ("transformer", "sct") => Some("6"),
                    (
                        "resistor" | "capacitor" | "inductor" | "potentiometer" | "trimmer"
                        | "switch_spst",
                        pin,
                    ) => Some(pin),
                    _ => None,
                };
                pad.map(|pad| vec![pad.to_owned()])
            };
            let pads = pads.ok_or_else(|| {
                format!(
                    "nothing says which pad of {} pin {pin} of {} is on: give its part a \
                     `pinout`, like `{pin}=1`",
                    footprint.name, section.reference
                )
            })?;
            if let Some(missing) = pads.iter().find(|pad| !footprint.has_pad(pad)) {
                return Err(format!(
                    "pin {pin} of {} would be on pad {missing}, and {} has pads {}",
                    section.reference,
                    footprint.name,
                    footprint.pad_names().join(", ")
                ));
            }
            found.insert((section.reference.to_owned(), (*pin).to_owned()), pads);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(kind: &str, params: &[(&str, &str)]) -> Part {
        serde_json::from_value(serde_json::json!({
            "id": "X1",
            "kind": kind,
            "params": params.iter().copied().collect::<BTreeMap<_, _>>(),
        }))
        .unwrap()
    }

    fn pads(found: &PinPads, reference: &str, pin: &str) -> String {
        found[&(reference.to_owned(), pin.to_owned())].join("+")
    }

    #[test]
    fn every_shipped_footprint_is_sound_and_its_name_is_its_own() {
        let mut names: Vec<&str> = shipped().iter().map(|made| made.name.as_str()).collect();
        assert!(names.len() >= 50, "{}", names.len());
        for footprint in shipped() {
            assert_eq!(
                footprint.problems(),
                Vec::<String>::new(),
                "{}",
                footprint.name
            );
            assert!(!footprint.about.is_empty(), "{}", footprint.name);
            // Every pad is inside the room the part takes.
            let [left, top, right, bottom] = footprint.courtyard;
            for pad in &footprint.pads {
                assert!(
                    pad.at[0] - pad.size[0] / 2 > left
                        && pad.at[0] + pad.size[0] / 2 < right
                        && pad.at[1] - pad.size[1] / 2 > top
                        && pad.at[1] + pad.size[1] / 2 < bottom,
                    "{} pad {}",
                    footprint.name,
                    pad.name
                );
            }
        }
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn the_packages_have_their_dimensions() {
        let apart = |name: &str, a: usize, b: usize| {
            let pads = &shipped_named(name).unwrap().pads;
            let (dx, dy) = (
                f64::from(pads[a].at[0] - pads[b].at[0]),
                f64::from(pads[a].at[1] - pads[b].at[1]),
            );
            dx.hypot(dy) / 1000.0
        };
        // A quarter-watt resistor on 0.4 inch; a DIP's rows 0.3 inch
        // apart and its pins a tenth.
        assert_eq!(apart("AXIAL-10.16", 0, 1), 10.16);
        assert_eq!(apart("DIP-8", 0, 7), 7.62);
        assert_eq!(apart("DIP-8", 0, 1), 2.54);
        // Pin 1 and pin 8 face each other, as do 4 and 5.
        let dip = shipped_named("dip-8").unwrap();
        assert_eq!(dip.pads[0].at[1], dip.pads[7].at[1]);
        assert_eq!(dip.pads[3].at[1], dip.pads[4].at[1]);
        // Nine pins on a circle of 11.9 mm, a tenth of a turn apart:
        // neighbours are 11.9 sin 18 degrees = 3.677 mm apart, and the
        // gap leaves the first and the last twice as many degrees.
        let chord = |degrees: f64| 11.9 * (degrees / 2.0).to_radians().sin();
        assert!((apart("NOVAL", 0, 1) - chord(36.0)).abs() < 0.002);
        assert!((apart("NOVAL", 0, 8) - chord(72.0)).abs() < 0.002);
        // Eight on 17.45 mm, an eighth of a turn apart all the way round.
        let chord = |degrees: f64| 17.45 * (degrees / 2.0).to_radians().sin();
        assert!((apart("OCTAL", 0, 1) - chord(45.0)).abs() < 0.002);
        assert!((apart("OCTAL", 0, 7) - chord(45.0)).abs() < 0.002);
        // Seen from above with the gap at the bottom, pin 1 is to the
        // right of it and pin 9 to the left.
        let noval = shipped_named("NOVAL").unwrap();
        assert!(noval.pads[0].at[0] > 0 && noval.pads[0].at[1] > 0);
        assert!(noval.pads[8].at[0] < 0 && noval.pads[8].at[1] > 0);
        // A TO-3's leads are 10.92 mm apart and its screws 30.15 mm.
        assert_eq!(apart("TO-3", 0, 1), 10.92);
        assert_eq!(apart("TO-3", 2, 3), 30.15);
        assert_eq!(said(mm(2.54)), "2.54 mm");
        assert_eq!(said(mm(10.0)), "10 mm");
    }

    #[test]
    fn a_component_gets_the_footprint_of_its_package_or_of_its_rating() {
        let wanted = |kind, value, part, supply| Wanted {
            kind,
            value,
            part,
            sections: 1,
            pins: 2,
            supply,
            seen: Seen::default(),
        };
        let of = |kind, value, supply| usual(&wanted(kind, value, None, supply));
        assert_eq!(of("resistor", Some("10k"), 9.0), Some("AXIAL-10.16"));
        let two_watts = part("resistor", &[("power", "2"), ("package", "axial")]);
        assert_eq!(
            usual(&wanted("resistor", Some("10k"), Some(&two_watts), 9.0)),
            Some("AXIAL-20.32")
        );
        // In a pedal on 9 V: a small film box, a small can.
        assert_eq!(of("capacitor", Some("100n"), 9.0), Some("BOX-5"));
        assert_eq!(of("capacitor", Some("51p"), 9.0), Some("DISC-2.5"));
        assert_eq!(of("capacitor", Some("47u"), 9.0), Some("RADIAL-6.3"));
        assert_eq!(of("capacitor_polarized", Some("1u"), 9.0), Some("RADIAL-5"));
        // On 470 V the same values are larger things.
        assert_eq!(of("capacitor", Some("22n"), 470.0), Some("BOX-10"));
        assert_eq!(of("capacitor", Some("100n"), 470.0), Some("BOX-15"));
        assert_eq!(of("capacitor", Some("50u"), 470.0), Some("RADIAL-16"));
        assert_eq!(of("capacitor", Some("470p"), 470.0), Some("BOX-5"));
        // What its record says it withstands counts before the supply.
        let rated = part("capacitor", &[("voltage", "630")]);
        assert_eq!(
            usual(&wanted("capacitor", Some("100n"), Some(&rated), 9.0)),
            Some("BOX-15")
        );
        // A package's name is taken where it says enough.
        for (kind, package, footprint) in [
            ("npn", "TO-92", Some("TO-92")),
            ("opamp", "DIP-8", Some("DIP-8")),
            ("diode", "DO-41", Some("DO-41")),
            ("triode", "noval B9A", Some("NOVAL")),
            ("pentode", "octal", Some("OCTAL")),
            ("potentiometer", "16 mm, solder lugs or PCB", Some("POT-16")),
            ("led", "5 mm", Some("LED-5")),
            ("resistor", "axial", None),
            ("capacitor", "radial 5 mm", None),
        ] {
            assert_eq!(of_package(kind, package), footprint, "{kind} {package}");
        }
        assert_eq!(of("inductor", Some("5"), 470.0), Some("WIRE-2"));
        assert_eq!(of("inductor", Some("2u"), 50.0), Some("CHOKE-8"));
        assert_eq!(of("voltage_source", Some("9"), 9.0), None);
        // Every kind of component that is a part has one.
        for kind in crate::circuit::kinds() {
            let is_part = !crate::bom::NOT_PARTS.contains(&kind.name);
            assert_eq!(of(kind.name, None, 9.0).is_some(), is_part, "{}", kind.name);
            if let Some(name) = of(kind.name, None, 9.0) {
                assert!(shipped_named(name).is_some(), "{name}");
            }
        }
    }

    fn section<'a>(reference: &'a str, kind: &'a str, pins: &[&'a str]) -> Section<'a> {
        Section {
            reference,
            letter: crate::circuit::split_reference(reference).and_then(|(_, letter)| letter),
            kind,
            pins: pins.to_vec(),
        }
    }

    #[test]
    fn pins_are_on_the_pads_the_part_and_the_package_put_them_on() {
        let to92 = shipped_named("TO-92").unwrap();
        let transistor = [section("Q1", "npn", &["c", "b", "e"])];
        // No part: the commonest order, emitter first.
        let usual = pads_of(&transistor, to92, None).unwrap();
        assert_eq!(pads(&usual, "Q1", "e"), "1");
        assert_eq!(pads(&usual, "Q1", "c"), "3");
        // A BC549 is the other way round.
        let bc549 = part("npn", &[("pinout", "CBE")]);
        let turned = pads_of(&transistor, to92, Some(&bc549)).unwrap();
        assert_eq!(pads(&turned, "Q1", "c"), "1");
        assert_eq!(pads(&turned, "Q1", "b"), "2");
        assert_eq!(pads(&turned, "Q1", "e"), "3");
        let jfet = pads_of(&[section("Q2", "jfet_n", &["d", "g", "s"])], to92, None).unwrap();
        assert_eq!(pads(&jfet, "Q2", "g"), "3");

        // A dual op-amp: two components in one case of eight pins.
        let dip = shipped_named("DIP-8").unwrap();
        let pins = ["+", "-", "out", "v+", "v-"];
        let dual = pads_of(
            &[
                section("U1a", "opamp", &pins),
                section("U1b", "opamp", &pins),
            ],
            dip,
            None,
        )
        .unwrap();
        assert_eq!(pads(&dual, "U1a", "out"), "1");
        assert_eq!(pads(&dual, "U1b", "out"), "7");
        assert_eq!(pads(&dual, "U1b", "+"), "5");
        assert_eq!(pads(&dual, "U1a", "v+"), "8");
        assert_eq!(pads(&dual, "U1b", "v-"), "4");
        let single = pads_of(&[section("U2", "opamp", &pins)], dip, None).unwrap();
        assert_eq!(pads(&single, "U2", "out"), "6");
        assert_eq!(pads(&single, "U2", "v+"), "7");

        // A 12AX7: two triodes and a heater, pins 4 and 5 together.
        let noval = shipped_named("NOVAL").unwrap();
        let twin = pads_of(
            &[
                section("V1a", "triode", &["p", "g", "k", "h1", "h2"]),
                section("V1b", "triode", &["p", "g", "k"]),
            ],
            noval,
            None,
        )
        .unwrap();
        assert_eq!(pads(&twin, "V1a", "p"), "1");
        assert_eq!(pads(&twin, "V1b", "p"), "6");
        assert_eq!(pads(&twin, "V1b", "k"), "8");
        assert_eq!(pads(&twin, "V1a", "h1"), "4+5");
        assert_eq!(pads(&twin, "V1a", "h2"), "9");
        let octal = shipped_named("OCTAL").unwrap();
        let power = pads_of(
            &[section("V4", "pentode", &["p", "g2", "g1", "k"])],
            octal,
            None,
        )
        .unwrap();
        assert_eq!(pads(&power, "V4", "p"), "3");
        assert_eq!(pads(&power, "V4", "g1"), "5");
        assert_eq!(pads(&power, "V4", "k"), "8");

        // Two-pin parts in order, but a diode's cathode on pad 1.
        let diode = pads_of(
            &[section("D1", "diode", &["a", "k"])],
            shipped_named("DO-35").unwrap(),
            None,
        )
        .unwrap();
        assert_eq!(pads(&diode, "D1", "k"), "1");

        // A part can write its pins out, and what nothing settles is
        // said, not guessed.
        let own = part("triode", &[("pinout", "p=7 g=2 k=3 h1=4/5")]);
        let odd = pads_of(
            &[section("V2", "triode", &["p", "g", "k", "h1"])],
            noval,
            Some(&own),
        )
        .unwrap();
        assert_eq!(pads(&odd, "V2", "p"), "7");
        assert_eq!(pads(&odd, "V2", "h1"), "4+5");
        let unsettled = pads_of(
            &[section("V2", "triode", &["p", "g", "k"])],
            shipped_named("DIP-8").unwrap(),
            None,
        )
        .unwrap_err();
        assert!(
            unsettled.starts_with("nothing says which pad of DIP-8 pin p of V2 is on"),
            "{unsettled}"
        );
        let short = pads_of(
            &[section("Q1", "npn", &["c", "b", "e"])],
            shipped_named("AXIAL-10.16").unwrap(),
            Some(&bc549),
        )
        .unwrap_err();
        assert_eq!(
            short,
            "nothing says which pad of AXIAL-10.16 pin e of Q1 is on: give its part a `pinout`, \
             like `e=1`"
        );
    }
}
