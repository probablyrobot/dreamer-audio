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
    /// Where metal of its body is over the board on its own side, that
    /// is no pad: each left, top, right, bottom. A round body is taken
    /// as the square about it. It stands `clear` off the board.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub metal: Vec<[i32; 4]>,
    /// Where it comes through a panel, for a control or a lamp that is
    /// mounted on the board: `x, y` of its shaft or lens and the diameter
    /// of the hole it needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<[i32; 3]>,
    /// How far its body stands off the board, for one that stands on its
    /// pins: what is on the other side of the board may have its leads
    /// under a body that stands clear of them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub clear: i32,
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
        if self.metal.iter().any(|[l, t, r, b]| {
            l >= r || t >= b || ![l, t, r, b].into_iter().all(|value| near(*value))
        }) {
            problems.push(
                "where its body is metal is left, top, right, bottom, with room between them"
                    .to_owned(),
            );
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

    /// Whether what comes through a panel comes through the board first:
    /// its place on the panel is at a hole of its own in the board, as a
    /// potentiometer's is whose pins are bent to the front. Such a part
    /// is on the side of the board that is away from the panel.
    pub fn through_board(&self) -> bool {
        self.panel.is_some_and(|panel| {
            self.holes
                .iter()
                .any(|hole| hole[0] == panel[0] && hole[1] == panel[1] && hole[2] >= panel[2])
        })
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
                metal: Vec::new(),
                panel: None,
                clear: 0,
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

    /// Metal of its body over the board: a rectangle about a middle.
    fn metal(mut self, x: f64, y: f64, width: f64, height: f64) -> Self {
        self.footprint.metal.push([
            mm(x - width / 2.0),
            mm(y - height / 2.0),
            mm(x + width / 2.0),
            mm(y + height / 2.0),
        ]);
        self
    }

    /// How far its body stands off the board.
    fn clear(mut self, height: f64) -> Self {
        self.footprint.clear = mm(height);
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

    /// A hole with no copper, and the room it takes.
    fn hole(mut self, x: f64, y: f64, diameter: f64) -> Self {
        let (x, y, diameter) = (mm(x), mm(y), mm(diameter));
        self.footprint.holes.push([x, y, diameter]);
        self.takes(
            x - diameter / 2,
            y - diameter / 2,
            x + diameter / 2,
            y + diameter / 2,
        );
        self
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

/// The resistors that lie down: how far apart the leads are, the body's
/// length and how far across it is, and the hole, by rising size.
const RESISTORS: &[[f64; 4]] = &[
    [7.62, 3.6, 1.8, 0.7],
    [10.16, 6.5, 2.5, 0.8],
    [12.7, 9.0, 3.2, 0.8],
    [15.24, 11.9, 4.5, 1.0],
    [20.32, 15.0, 5.0, 1.0],
    [25.4, 17.0, 6.0, 1.0],
    [30.48, 24.0, 8.0, 1.2],
];

/// The bodies the capacitors that lie down are made for: so long, so
/// far across, in millimetres, by rising size. Ours.
const AXIAL_FILM: &[[f64; 2]] = &[
    [13.0, 6.0],
    [19.0, 8.0],
    [26.0, 10.0],
    [32.0, 13.0],
    [40.0, 17.0],
];
const AXIAL_POLAR: &[[f64; 2]] = &[
    [20.0, 10.0],
    [28.0, 14.0],
    [36.0, 16.0],
    [40.0, 21.0],
    [50.0, 26.0],
];

/// How far apart the leads of a part that lies down are, for a body so
/// long: room to bend each lead 2.5 mm from the body's end, and on a
/// grid of a tenth of an inch. Ours.
fn lying_pitch(length: f64) -> f64 {
    ((length + 5.0) / 2.54).ceil() * 2.54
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
    // A can is as much wider than its name as its maker's sheet lets it
    // be: half a millimetre, and a millimetre and a half for one that
    // snaps in.
    let radius = (diameter + if diameter >= 20.0 { 1.5 } else { 0.5 }) / 2.0;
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
    // The body as the sheet has it at its largest: 6.6 mm across, and
    // 19.69 mm long for fourteen pins as for sixteen.
    let long: f64 = if pins == 14 {
        19.7
    } else {
        pitch * each as f64
    };
    let (half, tall) = (3.3, long / 2.0);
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
/// from above, starting after the gap, which is at the bottom. `hole`
/// is a pad's width and its drill.
fn socket(
    name: &str,
    about: &str,
    pins: usize,
    places: usize,
    circle: f64,
    body: f64,
    hole: [f64; 2],
) -> Footprint {
    let [pad, drill] = hole;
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
            pad,
            drill,
        );
    }
    made.circle(0.0, 0.0, body / 2.0)
        .line(0.0, body / 2.0 - 1.5, 0.0, body / 2.0)
        .done()
}

fn made() -> Vec<Footprint> {
    let mut all = Vec::new();
    for ([pitch, length, width, drill], about) in RESISTORS.iter().copied().zip([
        "an eighth-watt resistor",
        "a quarter-watt resistor",
        "a half-watt resistor",
        "a small one-watt resistor (0414)",
        "a one-watt or two-watt resistor",
        "a three-watt resistor",
        "a five-watt resistor",
    ]) {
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
            1.0,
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
            1.5,
        ),
    ] {
        all.push(diode(name, about, pitch, length, width, drill));
    }
    // The lens and the flange under it, as Kingbright's sheets have them.
    for (diameter, flange) in [(3.0, 3.2), (5.0, 5.9)] {
        let flange: f64 = flange;
        all.push(
            Make::new(
                &format!("LED-{diameter}"),
                &format!("a {diameter} mm LED; pad 1 is the cathode, at the flat"),
            )
            .pad("1", -1.27, 0.0, 1.7, 0.9)
            .pad("2", 1.27, 0.0, 1.7, 0.9)
            .circle(0.0, 0.0, flange / 2.0)
            .line(
                -flange / 2.0,
                -diameter / 4.0,
                -flange / 2.0,
                diameter / 4.0,
            )
            .panel(0.0, 0.0, diameter + 0.2)
            .done(),
        );
    }
    for (name, about, pitch, length, width) in [
        ("DISC-2.5", "a small ceramic capacitor", 2.54, 4.5, 2.6),
        ("DISC-5", "a ceramic disc capacitor", 5.08, 7.5, 3.2),
        (
            "BOX-5",
            "a film capacitor in a box, 5 mm between its leads",
            5.0,
            7.2,
            3.5,
        ),
        (
            "BOX-7.5",
            "a film capacitor in a box, 7.5 mm between its leads",
            7.5,
            10.3,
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
    // Capacitors lying down, by the body they are made for: a film
    // capacitor with a lead at each end, and an electrolytic one.
    for (family, what, polar, sizes) in [
        ("AXIAL-FILM", "a film capacitor", false, AXIAL_FILM),
        (
            "AXIAL-POLAR",
            "an electrolytic capacitor",
            true,
            AXIAL_POLAR,
        ),
    ] {
        for [length, across] in sizes {
            let pitch = lying_pitch(*length);
            let drill = if *length >= 36.0 { 1.2 } else { 1.0 };
            let mut made = axial(
                &format!("{family}-{length}x{across}"),
                &format!(
                    "{what} lying down, a lead at each end, its body up to {length} mm long and \
                     {across} mm across, its leads {pitch} mm apart{}",
                    if polar { "; pad 1 is the positive" } else { "" }
                ),
                pitch,
                *length,
                *across,
                drill,
            );
            if polar {
                // The plus, over the lead of the positive end.
                let (x, y) = (-length / 2.0 - 1.4, -across / 2.0);
                made.lines.push([mm(x - 0.7), mm(y), mm(x + 0.7), mm(y)]);
                made.lines.push([mm(x), mm(y - 0.7), mm(x), mm(y + 0.7)]);
            }
            all.push(made);
        }
    }
    all.push(
        row(
            "TO-92",
            "a small transistor, its leads spread to 2.54 mm; pads 1 to 3 from the left, the \
             flat facing you",
            3,
            2.54,
            1.6,
            0.9,
        )
        .line(-2.6, 1.6, 2.6, 1.6)
        .line(-2.6, 1.6, -2.6, -1.2)
        .line(2.6, 1.6, 2.6, -1.2)
        .line(-2.6, -1.2, -1.3, -2.6)
        .line(2.6, -1.2, 1.3, -2.6)
        .line(-1.3, -2.6, 1.3, -2.6)
        .done(),
    );
    all.push(
        row(
            "TO-126",
            "a medium-power transistor standing up; pads 1 to 3 from the left, the label \
             facing you",
            3,
            2.54,
            1.9,
            1.2,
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
            1.3,
        )
        .body(0.0, -1.0, 10.6, 4.9)
        .line(-5.3, -2.1, 5.3, -2.1)
        .done(),
    );
    all.push(
        row(
            "TO-247",
            "a large power transistor standing up; pads 1 to 3 from the left, the label facing \
             you",
            3,
            5.46,
            3.0,
            1.8,
        )
        .body(0.0, -0.6, 16.0, 5.4)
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
        .circle(0.0, 0.0, 13.4)
        .line(-19.7, 0.0, -13.4, 0.0)
        .line(13.4, 0.0, 19.7, 0.0)
        .done(),
    );
    all.extend([dip(8), dip(14), dip(16)]);
    all.push(socket(
        "NOVAL",
        "a nine-pin tube socket for a board (B9A), its pins on a circle of 21 mm; pins \
         counter-clockwise from the gap, seen from above",
        9,
        10,
        21.0,
        22.8,
        [3.0, 1.8],
    ));
    all.push(socket(
        "OCTAL",
        "an eight-pin tube socket for a board, its pins on a circle of 17.2 mm; pins \
         counter-clockwise from the key, seen from above",
        8,
        8,
        17.2,
        30.0,
        [2.8, 1.6],
    ));
    // Taiwan Alpha's 16 mm potentiometer, by the terminal it has: how far
    // its shaft is from the row of its three pins, which are 5 mm apart
    // in holes of 1.2 mm. Its body is 17 mm across, round the shaft.
    // The long pins hold the body off the board: their shoulder is
    // 10.7 mm behind the face the body sits against and the body is
    // 9.1 mm deep, which leaves 1.6 mm. The short ones' shoulder is
    // 7.9 mm behind it, so that body reaches past the board's face.
    for (name, about, away, clear) in [
        (
            "POT-16",
            "a 16 mm potentiometer standing on its pins, bent back and long (Alpha RV16AF-41): \
             its shaft 16 mm from the pins; pads 1 to 3 from the left, the shaft towards you",
            16.0,
            1.6,
        ),
        (
            "POT-16-40",
            "a 16 mm potentiometer standing on its pins, bent back and short (Alpha RV16AF-40): \
             its shaft 13.6 mm from the pins; pads 1 to 3 from the left, the shaft towards you",
            13.6,
            0.0,
        ),
    ] {
        all.push(
            row(name, about, 3, 5.0, 2.4, 1.2)
                .circle(0.0, -away, 8.5)
                .metal(0.0, -away, 17.0, 17.0)
                .line(-6.2, -away + 5.8, -6.2, 0.0)
                .line(6.2, -away + 5.8, 6.2, 0.0)
                .panel(0.0, -away, 7.5)
                .clear(clear)
                .done(),
        );
    }
    // The 24 mm one has its three pins on a circle about the shaft, 25
    // degrees apart: the middle one is the footprint's middle.
    {
        let (away, turn): (f64, f64) = (18.8, 25.0);
        let (across, back) = (
            away * turn.to_radians().sin(),
            away - away * turn.to_radians().cos(),
        );
        all.push(
            Make::new(
                "POT-24",
                "a 24 mm potentiometer standing on its pins, bent back (Alpha RV24AF-40): its \
                 shaft 18.8 mm from the middle pin; pads 1 to 3 from the left, the shaft towards \
                 you",
            )
            .pad("1", -across, -back, 2.4, 1.2)
            .pad("2", 0.0, 0.0, 2.4, 1.2)
            .pad("3", across, -back, 2.4, 1.2)
            .circle(0.0, -away, 12.0)
            .metal(0.0, -away, 24.0, 24.0)
            .line(-across, -back, -across, -away + 10.4)
            .line(across, -back, across, -away + 10.4)
            .panel(0.0, -away, 8.5)
            .done(),
        );
    }
    all.push(
        // Its pins are bent to the front, so it is behind the board and
        // its bush comes through it, with the tab beside: seen from
        // behind, as it is put on, its pins run from the right.
        Make::new(
            "POT-16-30",
            "a 16 mm potentiometer behind the board, its pins bent to the front (Alpha \
             RV16AF-30): its bush through a hole 10.9 mm from the pins; pads 1 to 3 from the \
             right, the shaft away from you",
        )
        .pad("1", 5.0, 0.0, 2.4, 1.2)
        .pad("2", 0.0, 0.0, 2.4, 1.2)
        .pad("3", -5.0, 0.0, 2.4, 1.2)
        .circle(0.0, -10.9, 8.5)
        .metal(0.0, -10.9, 17.0, 17.0)
        .line(-6.2, -5.1, -6.2, 0.0)
        .line(6.2, -5.1, 6.2, 0.0)
        .hole(0.0, -10.9, 7.5)
        .hole(7.5, -10.9, 3.0)
        .panel(0.0, -10.9, 7.5)
        .done(),
    );
    all.push(
        row(
            "POT-9",
            "a 9 mm potentiometer standing on the board (Alpha RD901F-40): its shaft 7.5 mm \
             from the pins; pads 1 to 3 from the left, and its two lugs",
            3,
            2.5,
            1.7,
            1.0,
        )
        .pad("M", -4.8, -7.5, 2.8, 1.8)
        .pad("M", 4.8, -7.5, 2.8, 1.8)
        .body(0.0, -6.675, 9.5, 11.35)
        .metal(0.0, -6.675, 9.5, 11.35)
        .panel(0.0, -7.5, 7.2)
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
            3.0,
            1.85,
        )
        .body(0.0, 0.0, 13.2, 8.0)
        .panel(0.0, 0.0, 6.35)
        .done(),
    );
    all.push(
        Make::new(
            "CHOKE-8",
            "a small inductor standing up, 5 mm between its leads",
        )
        .pad("1", -2.5, 0.0, 1.8, 0.9)
        .pad("2", 2.5, 0.0, 1.8, 0.9)
        .circle(0.0, 0.0, 4.6)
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

/// The sheet a footprint that comes with the app is held to: a maker's
/// or a standard's, read on the day it says. The figures are the
/// sheet's; the footprint is made here and is no one's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Held {
    pub whose: &'static str,
    pub part: &'static str,
    pub page: &'static str,
    pub day: &'static str,
    /// The thickest its lead is, across the corners of one that is not
    /// round; nothing where the sheet gives the board's hole itself.
    pub lead: Option<i32>,
    /// Which of the footprint's figures are the sheet's, and which ours.
    pub said: &'static str,
}

/// The day the sheets were read.
const READ: &str = "2026-12-29";

const fn sheet(
    whose: &'static str,
    part: &'static str,
    page: &'static str,
    lead: Option<i32>,
    said: &'static str,
) -> Held {
    Held {
        whose,
        part,
        page,
        day: READ,
        lead,
        said,
    }
}

const ALPHA_16: &str = "https://www.taiwanalpha.com/downloads?id=94&target=products";
const WIMA_MKP: &str = "https://www.wima.de/wp-content/uploads/media/e_WIMA_MKP_10.pdf";
const UVR: &str = "https://www.nichicon.co.jp/english/series_items/catalog_pdf/e-uvr.pdf";
const LGU: &str = "https://www.nichicon.co.jp/english/series_items/catalog_pdf/e-lgu.pdf";
const PR: &str = "https://www.vishay.com/docs/28729/pr010203.pdf";
const MB: &str = "https://www.vishay.com/docs/28766/mbxsma.pdf";
const K: &str = "https://www.vishay.com/docs/45171/kseries.pdf";
const CAN: &str = "the sheet's: the distance between its leads, their diameter, the can at its \
                   widest (0.5 mm over its name); ours: the hole";
const SNAP: &str = "the sheet's: the board's two holes of 2 mm, 10 mm apart, the can at its \
                    widest (1.5 mm over its name)";
const BOX: &str = "the sheet's: the distance between its pins, their diameter, the box's \
                   length; ours: the hole, and the box's width, which is one of the several \
                   the sheet has for this pitch (a wider one overhangs the outline)";

/// The footprints that are held to a sheet, each with its sheet.
const HELD: &[(&[&str], Held)] = &[
    (
        &["AXIAL-7.62"],
        sheet(
            "Vishay",
            "MBA/SMA 0204, a metal film resistor",
            MB,
            Some(500),
            "the sheet's: the body (3.6 by 1.6 mm at most), the lead, and that its leads may \
             be 5 mm apart or more; ours: the distance between the pads, the hole, and calling \
             it an eighth of a watt",
        ),
    ),
    (
        &["AXIAL-10.16"],
        sheet(
            "Vishay",
            "MBB/SMA 0207, a metal film resistor",
            MB,
            Some(600),
            "the sheet's: the body (6.5 by 2.5 mm at most), the lead, and that its leads may \
             be 10 mm apart or more; ours: the distance between the pads, the hole, and \
             calling it a quarter of a watt",
        ),
    ),
    (
        &["AXIAL-15.24"],
        sheet(
            "Vishay",
            "MBE/SMA 0414, a metal film resistor",
            MB,
            Some(800),
            "the sheet's: the body (11.9 by 4.2 mm at most), the lead, and that its leads may \
             be 15 mm apart or more; ours: the distance between the pads, the hole",
        ),
    ),
    (
        &["AXIAL-20.32"],
        sheet(
            "Vishay",
            "PR02, a power metal film resistor",
            PR,
            Some(830),
            "the sheet's: the body (10 by 3.9 mm at most, 12 mm with the lacquer on its \
             leads), the lead; ours: the distance between the pads, the outline, which is \
             larger, the hole",
        ),
    ),
    (
        &["AXIAL-25.4"],
        sheet(
            "Vishay",
            "PR03, a power metal film resistor",
            PR,
            Some(830),
            "the sheet's: the body (16.7 by 5.2 mm at most, 19.5 mm with the lacquer on its \
             leads), the lead; ours: the distance between the pads, the outline, which is \
             larger, the hole",
        ),
    ),
    (
        &["DO-35"],
        sheet(
            "Vishay",
            "1N4148, DO-35 (DO-204AH)",
            "https://www.vishay.com/docs/81857/1n4148.pdf",
            Some(550),
            "the sheet's: the body (3.4 by 1.75 mm at most), the lead; ours: the distance \
             between the pads, the outline, which is larger, the hole",
        ),
    ),
    (
        &["DO-41"],
        sheet(
            "Vishay",
            "1N4001 to 1N4007, DO-41 (DO-204AL)",
            "https://www.vishay.com/docs/88503/1n4001.pdf",
            Some(860),
            "the sheet's: the body (5.2 by 2.7 mm at most), the lead; ours: the distance \
             between the pads, the hole",
        ),
    ),
    (
        &["DO-201"],
        sheet(
            "Vishay",
            "1N5400 to 1N5408, DO-201AD",
            "https://www.vishay.com/docs/88516/1n5400.pdf",
            Some(1_320),
            "the sheet's: the body (9.5 by 5.3 mm at most), the lead; ours: the distance \
             between the pads, the hole",
        ),
    ),
    (
        &["LED-3"],
        sheet(
            "Kingbright",
            "WP710A10ID, a 3 mm (T-1) lamp",
            "https://www.kingbrightusa.com/images/catalog/SPEC/WP710A10ID.pdf",
            None,
            "the sheet's: the board's two holes of 0.9 mm, 2.54 mm apart, the flange of \
             3.2 mm, and that the shorter lead is the cathode; ours: the hole in the panel, \
             and that the cathode is drawn at the flat",
        ),
    ),
    (
        &["LED-5"],
        sheet(
            "Kingbright",
            "WP7113ID, a 5 mm (T-1 3/4) lamp",
            "https://www.kingbrightusa.com/images/catalog/SPEC/WP7113ID.pdf",
            None,
            "the sheet's: the board's two holes of 0.9 mm, 2.54 mm apart, the flange of \
             5.9 mm, and that the shorter lead is the cathode; ours: the hole in the panel, \
             and that the cathode is drawn at the flat",
        ),
    ),
    (
        &["DISC-2.5"],
        sheet(
            "Vishay",
            "K series, a ceramic capacitor on two leads, sizes 10 and 15",
            K,
            Some(550),
            "the sheet's: its leads 2.5 mm apart, give or take 0.8, their diameter, how \
             thick it is (2.6 mm at most); ours: the distance between the pads, which is \
             2.54 mm, the outline's length, which is larger, the hole",
        ),
    ),
    (
        &["DISC-5"],
        sheet(
            "Vishay",
            "K series, a ceramic capacitor on two leads, size 20",
            K,
            Some(550),
            "the sheet's: its leads 5 mm apart, give or take 0.8, their diameter, how thick \
             it is (3.2 mm at most); ours: the distance between the pads, which is 5.08 mm, \
             the outline's length, which is larger, the hole",
        ),
    ),
    (
        &["BOX-5"],
        sheet(
            "WIMA",
            "MKS 2, a film capacitor with its pins 5 mm apart",
            "https://www.wima.de/wp-content/uploads/media/e_WIMA_MKS_2.pdf",
            Some(500),
            "the sheet's: the distance between its pins, their diameter, the box's length \
             (7.2 mm); ours: the hole, and the box's width, which is one of the sheet's, from \
             2.5 to 11 mm (a wider one overhangs the outline)",
        ),
    ),
    (
        &["BOX-7.5", "BOX-10"],
        sheet("WIMA", "MKP 10, a film capacitor", WIMA_MKP, Some(600), BOX),
    ),
    (
        &["BOX-15", "BOX-22.5", "BOX-27.5"],
        sheet("WIMA", "MKP 10, a film capacitor", WIMA_MKP, Some(800), BOX),
    ),
    (
        &["RADIAL-5", "RADIAL-6.3"],
        sheet(
            "Panasonic",
            "FC-A, an electrolytic capacitor",
            "https://industrial.panasonic.com/cdbs/www-data/pdf/RDF0000/ABA0000C1209.pdf",
            Some(550),
            CAN,
        ),
    ),
    (
        &["RADIAL-8", "RADIAL-10", "RADIAL-12.5"],
        sheet(
            "Nichicon",
            "UVR, an electrolytic capacitor",
            UVR,
            Some(600),
            CAN,
        ),
    ),
    (
        &["RADIAL-16", "RADIAL-18"],
        sheet(
            "Nichicon",
            "UVR, an electrolytic capacitor",
            UVR,
            Some(800),
            CAN,
        ),
    ),
    (
        &["RADIAL-22", "RADIAL-30", "RADIAL-35"],
        sheet(
            "Nichicon",
            "LGU, an electrolytic capacitor that snaps in",
            LGU,
            None,
            SNAP,
        ),
    ),
    (
        &["TO-92"],
        sheet(
            "onsemi",
            "TO-92 (TO-226), case 29-11, with its leads bent",
            "https://www.onsemi.com/pdf/datasheet/2n3903-d.pdf",
            Some(740),
            "the sheet's: its bent leads 2.4 to 2.8 mm apart, the lead (0.54 by 0.5 mm at \
             most), the body (5.2 mm across, 4.19 mm from its flat to its back); ours: the \
             hole, and where the leads are between the flat and the back",
        ),
    ),
    (
        &["TO-126"],
        sheet(
            "onsemi",
            "TO-225 (TO-126), case 77-09",
            "https://www.onsemi.com/pdf/datasheet/bd135-d.pdf",
            Some(1_100),
            "the sheet's: its leads 2.04 to 2.54 mm apart, the lead (0.9 by 0.63 mm at \
             most), the body (7.8 by 3 mm at most); ours: the pads at the most the sheet \
             lets the leads be apart, the outline, which is larger, the hole",
        ),
    ),
    (
        &["TO-220"],
        sheet(
            "onsemi",
            "TO-220, case 221A",
            "https://www.onsemi.com/pdf/datasheet/tip41a-d.pdf",
            Some(1_140),
            "the sheet's: its leads 2.54 mm apart, the lead (0.96 by 0.61 mm at most), the \
             body (10.53 by 4.83 mm at most); ours: the hole, and where the leads are between \
             its front and its tab",
        ),
    ),
    (
        &["TO-247"],
        sheet(
            "Vishay",
            "IRFP240, TO-247AC",
            "https://www.vishay.com/docs/91210/irfp240.pdf",
            Some(1_660),
            "the sheet's: its leads 5.46 mm apart, the lead (1.4 by 0.89 mm at most), the \
             body (15.87 by 5.31 mm at most); ours: the hole, and where the leads are between \
             its front and its back",
        ),
    ),
    (
        &["TO-3"],
        sheet(
            "onsemi",
            "TO-204 (TO-3), case 1-07",
            "https://www.onsemi.com/pdf/datasheet/2n3055-d.pdf",
            Some(1_090),
            "the sheet's: the two leads 10.92 mm apart and 16.89 mm from a screw, the screws \
             30.15 mm apart in holes of 4.19 mm at most, the lead, the case (26.67 mm across \
             at most, 39.37 mm long); ours: the holes for the leads and for the screws",
        ),
    ),
    (
        &["DIP-8"],
        sheet(
            "Texas Instruments",
            "P (R-PDIP-T8), which falls within JEDEC MS-001",
            "https://www.ti.com/lit/ml/mpdi001a/mpdi001a.pdf",
            Some(590),
            "the sheet's: its pins 2.54 mm apart in rows 7.62 mm apart, the pin (0.53 by \
             0.25 mm), the body (10.16 by 6.6 mm at most); ours: the hole",
        ),
    ),
    (
        &["DIP-14", "DIP-16"],
        sheet(
            "Texas Instruments",
            "N (R-PDIP-T), which falls within JEDEC MS-001",
            "https://www.ti.com/lit/ml/mpdi002c/mpdi002c.pdf",
            Some(590),
            "the sheet's: its pins 2.54 mm apart in rows 7.62 mm apart, the pin (0.53 by \
             0.25 mm), the body (19.69 by 6.6 mm at most); ours: the hole",
        ),
    ),
    (
        &["NOVAL"],
        sheet(
            "Belton",
            "VT9-PT, a nine-pin socket for a board",
            "https://partsconnexion.com/product_images/downloads/BELTON-75293.pdf",
            None,
            "the sheet's: the board's nine holes of 1.8 mm on a circle of 21 mm, 36 degrees \
             apart with twice that between the last and the first, the body of 22.8 mm. A \
             socket of another maker has its pins on another circle: the tube's own, which \
             the sheet does not give, is not the board's",
        ),
    ),
    (
        &["OCTAL"],
        sheet(
            "Belton",
            "VT8-PT, an eight-pin socket for a board",
            "https://partsconnexion.com/product_images/downloads/BELTON-54795.pdf",
            None,
            "the sheet's: the board's eight holes of 1.6 mm on a circle of 17.2 mm, 45 \
             degrees apart, the body of 30 mm. Not in the footprint: its saddle of 50 by \
             34 mm with two screws 40 mm apart, which the sheet draws 2.5 degrees off the \
             pins and does not say towards which pin",
        ),
    ),
    (
        &["POT-16"],
        sheet(
            "Taiwan Alpha",
            "RV16AF-41, the 16 mm metal shaft series",
            ALPHA_16,
            None,
            "the sheet's: the board's three holes of 1.2 mm, 5 mm apart, the shaft 16 mm \
             from them, the body of 17 mm, the hole of 7.5 mm for its bush",
        ),
    ),
    (
        &["POT-16-40"],
        sheet(
            "Taiwan Alpha",
            "RV16AF-40, the 16 mm metal shaft series",
            ALPHA_16,
            None,
            "the sheet's: the board's three holes of 1.2 mm, 5 mm apart, the shaft 13.6 mm \
             from them, the body of 17 mm, the hole of 7.5 mm for its bush",
        ),
    ),
    (
        &["POT-16-30"],
        sheet(
            "Taiwan Alpha",
            "RV16AF-30, the 16 mm metal shaft series",
            ALPHA_16,
            None,
            "the sheet's: the board's three holes of 1.2 mm, 5 mm apart, the hole of 7.5 mm \
             for its bush 10.9 mm from them and the hole of 3 mm for its tab 7.5 mm beside \
             that, the body of 17 mm",
        ),
    ),
    (
        &["POT-9"],
        sheet(
            "Taiwan Alpha",
            "RD901F-40-00D, the 9 mm metal shaft series",
            "https://static.chipdip.ru/lib/057/DOC027057353.pdf",
            None,
            "the sheet's: the board's three holes of 1 mm over 5 mm, the shaft and the two \
             lugs 7.5 mm from them, the body (9.5 mm across, 4.85 mm beyond the shaft and \
             6.5 mm before it); worked out: the lugs 4.8 mm either side, from slots of 1.8 by \
             1.1 mm that are 11.4 mm over both; ours: a round hole of 1.8 mm for each slot, \
             and the hole of 7.2 mm in the panel for its M7 bush",
        ),
    ),
    (
        &["TRIM-3362"],
        sheet(
            "Bourns",
            "3362P, a square trimmer adjusted from the top",
            "https://www.bourns.com/docs/Product-Datasheets/3362.pdf",
            Some(490),
            "the sheet's: its pins 2.54 mm apart with the wiper 2.54 mm out of their row, \
             the pin, the body (6.6 by 6.99 mm); ours: the hole, and where the pins are \
             under the body",
        ),
    ),
    (
        &["TOGGLE-3"],
        sheet(
            "E-Switch",
            "100 series miniature toggle, one pole, for a board (M2)",
            "https://configured-product-images.s3.amazonaws.com/Datasheets/100.pdf",
            None,
            "the sheet's: the board's three holes of 1.85 mm, 4.7 mm apart, the bush of \
             1/4 inch over the middle one; ours: the outline, which was not read from the \
             sheet for one pole",
        ),
    ),
    (
        &["CHOKE-8"],
        sheet(
            "Bourns",
            "RLB1014, an inductor standing on two leads",
            "https://www.bourns.com/docs/Product-Datasheets/RLB.pdf",
            Some(650),
            "the sheet's: its leads 5 mm apart, give or take 0.8, their diameter, the body \
             (8.7 mm across, give or take 0.5); ours: the hole",
        ),
    ),
];

/// The footprints that are held to no sheet yet, with what was looked
/// for: ours, as they commonly are, and not verified.
const NOT_HELD: &[(&[&str], &str)] = &[
    (
        &["AXIAL-12.7"],
        "no sheet was read for a half-watt resistor of 9 by 3.2 mm",
    ),
    (
        &["AXIAL-30.48"],
        "no sheet was read for a five-watt resistor of 24 by 8 mm (Vishay's for its AC \
         series could not be fetched)",
    ),
    (
        &[
            "AXIAL-FILM-13x6",
            "AXIAL-FILM-19x8",
            "AXIAL-FILM-26x10",
            "AXIAL-FILM-32x13",
            "AXIAL-FILM-40x17",
        ],
        "dimensions assumed, not read from a sheet: every size of it is ours, by the body it is \
         named for, and no maker's sheet was read for a film capacitor that lies down, whose \
         bodies differ from maker to maker. Assumed: the five bodies, the leads 5 mm further \
         apart than the body is long, the holes. Measure the part before ordering",
    ),
    (
        &[
            "AXIAL-POLAR-20x10",
            "AXIAL-POLAR-28x14",
            "AXIAL-POLAR-36x16",
            "AXIAL-POLAR-40x21",
            "AXIAL-POLAR-50x26",
        ],
        "dimensions assumed, not read from a sheet: every size of it is ours, by the body it is \
         named for, and no maker's sheet was read for an electrolytic capacitor that lies down, \
         whose bodies differ from maker to maker. Assumed: the five bodies, the leads 5 mm \
         further apart than the body is long, the holes. Measure the part before ordering",
    ),
    (
        &["POT-24"],
        "dimensions assumed, not read from a sheet. Its layout follows the drawing of the \
         RV24AF-40 in Taiwan Alpha's sheet for its 24 mm metal shaft series \
         (https://www.taiwanalpha.com/downloads?id=104&target=products), looked at on \
         2027-01-02: the figures were taken off the drawing's picture by eye and none was held \
         to the sheet. Assumed: the three holes of 1.2 mm, the circle of 18.8 mm about the shaft \
         they are on, the 25 degrees between them, the body of 24 mm, the bush of M8. Ours: the \
         pads of 2.4 mm and the hole of 8.5 mm in a panel. Measure the part before ordering",
    ),
    (
        &["DO-7"],
        "no sheet was read for a DO-7 diode (a seller's for a germanium diode could not be \
         fetched)",
    ),
];

/// The sheet the footprint called `name` is held to, if it comes with
/// the app and is held to one.
pub fn sheet_of(name: &str) -> Option<&'static Held> {
    HELD.iter()
        .find(|(names, _)| names.contains(&name))
        .map(|(_, sheet)| sheet)
}

/// Why the footprint called `name` is not verified, if it comes with
/// the app and is a part's: what was looked for and not found. Pads for
/// wires are no part's, and have nothing to be held to.
pub fn unverified(name: &str) -> Option<&'static str> {
    NOT_HELD
        .iter()
        .find(|(names, _)| names.contains(&name))
        .map(|(_, why)| *why)
}

/// How much wider than the thickest lead a hole is at the least, ours.
pub const OVER_LEAD: i32 = 100;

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
        // The terminal a 16 mm one states, as Alpha's order code has it
        // (`16 mm, RV16AF-30`): the long pins bent back where it states
        // none.
        // One that has lugs to solder wires to and no pins for a board
        // is not on the board: a pad for each of its three wires.
        ("potentiometer", _) if words.contains("lug") && !words.contains("pcb") => Some("WIRE-3"),
        ("potentiometer", "24") => Some("POT-24"),
        ("potentiometer", "16") if words.contains("-30") => Some("POT-16-30"),
        ("potentiometer", "16") if words.contains("-40") => Some("POT-16-40"),
        ("potentiometer", "16") => Some("POT-16"),
        ("potentiometer", "9") => Some("POT-9"),
        ("led", "5") => Some("LED-5"),
        ("led", "3") => Some("LED-3"),
        _ => None,
    }
}

/// The two sizes a package's words state, in millimetres, in the order
/// they are written: `axial 12 x 5 mm`, `radial 16x31.5`. None where
/// they state one size or none: `radial 5 mm` is the distance between
/// its leads.
pub fn body_of(package: &str) -> Option<[f64; 2]> {
    let words = package.to_lowercase().replace('×', "x");
    let parts: Vec<&str> = words.split('x').collect();
    parts.windows(2).find_map(|pair| {
        let size = |word: Option<&str>| -> Option<f64> {
            word?
                .trim_end_matches("mm")
                .parse::<f64>()
                .ok()
                .filter(|size| size.is_finite() && *size > 0.0 && *size <= 200.0)
        };
        Some([
            size(pair[0].split_whitespace().next_back())?,
            size(pair[1].split_whitespace().next())?,
        ])
    })
}

/// A footprint that is smaller than the body its part's record states.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Smaller {
    /// The body stated, as it bears on the board, in millimetres: the
    /// length and how far across of one that lies down; how far across
    /// a can that stands is, twice.
    pub stated: [f64; 2],
    /// What the footprint takes, in the same order.
    pub takes: [f64; 2],
    /// Whether that is the body the footprint is made for, as one of
    /// those that come with the app and are sized by their body is, or
    /// only the room of its courtyard, which a body must be inside.
    pub made_for: bool,
    /// Whether it is a can that stands.
    pub stands: bool,
}

/// The body one of the footprints that come with the app is made for,
/// where it is sized by its body: the resistors that lie down, the
/// capacitors that lie down, and the cans that stand, by how far across.
fn made_for(name: &str) -> Option<[f64; 2]> {
    shipped_named(name).filter(|found| found.name == name)?;
    if let Some(size) = name
        .strip_prefix("AXIAL-FILM-")
        .or_else(|| name.strip_prefix("AXIAL-POLAR-"))
    {
        return body_of(size);
    }
    if let Some(pitch) = name.strip_prefix("AXIAL-") {
        return RESISTORS
            .iter()
            .find(|size| size[0].to_string() == pitch)
            .map(|size| [size[1], size[2]]);
    }
    let across: f64 = name.strip_prefix("RADIAL-")?.parse().ok()?;
    Some([across, across])
}

/// Whether a footprint is smaller than the body a package's words
/// state, and by what. Only of a package whose two sizes are known for
/// what they are: `axial 12 x 5 mm` lies down, so long and so far
/// across; `radial 16x31.5` stands, so far across and so tall, and its
/// height asks nothing of the board. None where the package states no
/// body, or one of another kind, or the footprint takes it.
pub fn smaller_than_body(package: &str, footprint: &Footprint) -> Option<Smaller> {
    let words = package.trim().to_lowercase();
    let stands = words.starts_with("radial");
    if !stands && !words.starts_with("axial") {
        return None;
    }
    let body = body_of(&words)?;
    let stated = if stands {
        [body[0], body[0]]
    } else {
        [body[0].max(body[1]), body[0].min(body[1])]
    };
    let (takes, made_for) = match made_for(&footprint.name) {
        Some(takes) => (takes, true),
        None => {
            let [left, top, right, bottom] = footprint.courtyard;
            let (wide, tall) = (
                f64::from(right - left) / 1000.0,
                f64::from(bottom - top) / 1000.0,
            );
            if stands {
                ([wide.min(tall), wide.min(tall)], false)
            } else {
                ([wide.max(tall), wide.min(tall)], false)
            }
        }
    };
    // A hundredth of a millimetre is no difference.
    (stated[0] > takes[0] + 0.01 || stated[1] > takes[1] + 0.01).then_some(Smaller {
        stated,
        takes,
        made_for,
        stands,
    })
}

/// The smallest of a family of footprints that lie down whose body
/// takes one so long and so far across; the largest where none does.
fn lying(family: &str, sizes: &[[f64; 2]], length: f64, across: f64) -> Option<&'static str> {
    let [long, wide] = sizes
        .iter()
        .find(|size| length <= size[0] && across <= size[1])
        .or(sizes.last())?;
    shipped_named(&format!("{family}-{long}x{wide}")).map(|found| found.name.as_str())
}

/// Nichicon's UVR series, as the table of sizes in its sheet has it
/// (CAT.8100M, read 2027-01-02): for each rated voltage, the most
/// microfarads a can of each diameter holds. It lists no can under 8 mm
/// across and none over 18.
const UVR_CANS: &[(f64, &[(f64, f64)])] = &[
    (
        6.3,
        &[
            (1000.0, 8.0),
            (3300.0, 10.0),
            (6800.0, 12.5),
            (15000.0, 16.0),
            (22000.0, 18.0),
        ],
    ),
    (
        10.0,
        &[
            (2200.0, 10.0),
            (4700.0, 12.5),
            (10000.0, 16.0),
            (15000.0, 18.0),
        ],
    ),
    (
        16.0,
        &[
            (470.0, 8.0),
            (1000.0, 10.0),
            (3300.0, 12.5),
            (6800.0, 16.0),
            (10000.0, 18.0),
        ],
    ),
    (
        25.0,
        &[
            (220.0, 8.0),
            (1000.0, 10.0),
            (2200.0, 12.5),
            (4700.0, 16.0),
            (6800.0, 18.0),
        ],
    ),
    (
        35.0,
        &[
            (470.0, 10.0),
            (1000.0, 12.5),
            (3300.0, 16.0),
            (4700.0, 18.0),
        ],
    ),
    (
        50.0,
        &[
            (100.0, 8.0),
            (330.0, 10.0),
            (1000.0, 12.5),
            (2200.0, 16.0),
            (3300.0, 18.0),
        ],
    ),
    (
        63.0,
        &[(330.0, 10.0), (470.0, 12.5), (1000.0, 16.0), (2200.0, 18.0)],
    ),
    (
        100.0,
        &[
            (33.0, 8.0),
            (100.0, 10.0),
            (330.0, 12.5),
            (470.0, 16.0),
            (1000.0, 18.0),
        ],
    ),
    (
        160.0,
        &[
            (10.0, 8.0),
            (33.0, 10.0),
            (100.0, 12.5),
            (220.0, 16.0),
            (330.0, 18.0),
        ],
    ),
    (
        200.0,
        &[
            (4.7, 8.0),
            (22.0, 10.0),
            (47.0, 12.5),
            (100.0, 16.0),
            (220.0, 18.0),
        ],
    ),
    (
        250.0,
        &[(4.7, 8.0), (10.0, 10.0), (47.0, 12.5), (100.0, 16.0)],
    ),
    (
        315.0,
        &[
            (2.2, 8.0),
            (10.0, 10.0),
            (22.0, 12.5),
            (47.0, 16.0),
            (100.0, 18.0),
        ],
    ),
    (
        350.0,
        &[
            (2.2, 8.0),
            (10.0, 10.0),
            (22.0, 12.5),
            (47.0, 16.0),
            (100.0, 18.0),
        ],
    ),
    (
        400.0,
        &[(1.0, 8.0), (4.7, 10.0), (10.0, 12.5), (47.0, 16.0)],
    ),
    (
        450.0,
        &[
            (1.0, 8.0),
            (4.7, 10.0),
            (10.0, 12.5),
            (33.0, 16.0),
            (47.0, 18.0),
        ],
    ),
];

/// How far across the can of an electrolytic capacitor is, for what it
/// holds and the voltage it is for: the can Nichicon's UVR series has
/// for the least of its rated voltages that is enough, where its table
/// has one. Where it has none the size is ours: a smaller can under
/// what the table starts at, up to 100 V (microfarads times volts, to
/// 250 for 5 mm and to 1000 for 6.3 mm); a can that snaps in over what
/// it ends at (22 mm to 2.2 times its last, 30 mm to 5 times, then
/// 35 mm); and over 450 V the row for 450 V, for as many microfarads
/// more as the voltage squared is more.
pub fn can_across(farads: f64, volts: f64) -> f64 {
    let mut micro = farads * 1e6;
    let row = match UVR_CANS.iter().find(|(rated, _)| volts <= *rated) {
        Some((_, row)) => row,
        None => {
            micro *= (volts / 450.0).powi(2);
            UVR_CANS[UVR_CANS.len() - 1].1
        }
    };
    if let Some((_, across)) = row.iter().find(|(most, _)| micro <= *most) {
        // Under the least the table lists at this voltage it lists no
        // can at all: a smaller one, where such are made.
        let listed = row[0].0;
        if *across <= 8.0 && micro < listed && volts <= 100.0 {
            return match micro * volts {
                cv if cv <= 250.0 => 5.0,
                cv if cv <= 1000.0 => 6.3,
                _ => 8.0,
            };
        }
        return *across;
    }
    let last = row[row.len() - 1].0;
    match micro / last {
        over if over <= 2.2 => 22.0,
        over if over <= 5.0 => 30.0,
        _ => 35.0,
    }
}

/// The can's footprint, by how far across it is.
fn can_named(across: f64) -> &'static str {
    match across {
        across if across <= 5.0 => "RADIAL-5",
        across if across <= 6.3 => "RADIAL-6.3",
        across if across <= 8.0 => "RADIAL-8",
        across if across <= 10.0 => "RADIAL-10",
        across if across <= 12.5 => "RADIAL-12.5",
        across if across <= 16.0 => "RADIAL-16",
        across if across <= 18.0 => "RADIAL-18",
        across if across <= 22.0 => "RADIAL-22",
        across if across <= 30.0 => "RADIAL-30",
        _ => "RADIAL-35",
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
    // A body the record states is the part's own size, and is taken
    // before any rating: a resistor of one watt is not one size.
    let package = part
        .and_then(|part| part.params.get("package"))
        .map(|package| package.trim().to_lowercase());
    let lies = package
        .as_deref()
        .is_some_and(|package| package.starts_with("axial"));
    let body = package.as_deref().and_then(body_of);
    match (kind, lies, body) {
        ("resistor", true, Some(body)) => {
            let (length, across) = (body[0].max(body[1]), body[0].min(body[1]));
            if let Some(found) = RESISTORS
                .iter()
                .find(|size| length <= size[1] && across <= size[2])
                .or(RESISTORS.last())
                .and_then(|size| shipped_named(&format!("AXIAL-{}", size[0])))
            {
                return Some((found.name.as_str(), By::Record));
            }
        }
        ("capacitor" | "capacitor_polarized", true, Some(body)) => {
            let (length, across) = (body[0].max(body[1]), body[0].min(body[1]));
            let found = if kind == "capacitor" {
                lying("AXIAL-FILM", AXIAL_FILM, length, across)
            } else {
                lying("AXIAL-POLAR", AXIAL_POLAR, length, across)
            };
            if let Some(found) = found {
                return Some((found, By::Record));
            }
        }
        // A can that stands: so far across, then so tall.
        ("capacitor" | "capacitor_polarized", false, Some(body))
            if package
                .as_deref()
                .is_some_and(|package| package.starts_with("radial")) =>
        {
            return Some((can_named(body[0]), By::Record));
        }
        _ => {}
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
        // One that lies down and states no body: the size is ours, by
        // what it holds and the voltage it is for.
        "capacitor" if lies => {
            let (volts, by) = volts(USUAL_FILM_VOLTS);
            let farads = farads().unwrap_or(100e-9);
            let size = match farads * 1e6 * volts * volts {
                cvv if cvv <= 2e3 => AXIAL_FILM[0],
                cvv if cvv <= 8e3 => AXIAL_FILM[1],
                cvv if cvv <= 40e3 => AXIAL_FILM[2],
                cvv if cvv <= 150e3 => AXIAL_FILM[3],
                _ => AXIAL_FILM[4],
            };
            (lying("AXIAL-FILM", AXIAL_FILM, size[0], size[1])?, by)
        }
        "capacitor_polarized" if lies => {
            let (volts, by) = volts(USUAL_CAN_VOLTS);
            let size = match can_across(farads().unwrap_or(10e-6), volts) {
                across if across <= 10.0 => AXIAL_POLAR[0],
                across if across <= 12.5 => AXIAL_POLAR[1],
                across if across <= 16.0 => AXIAL_POLAR[2],
                across if across <= 18.0 => AXIAL_POLAR[3],
                _ => AXIAL_POLAR[4],
            };
            (lying("AXIAL-POLAR", AXIAL_POLAR, size[0], size[1])?, by)
        }
        "resistor" => {
            let (watts, by) = watts(USUAL_WATTS);
            let footprint = match watts {
                watts if watts <= 0.125 => "AXIAL-7.62",
                watts if watts <= 0.25 => "AXIAL-10.16",
                watts if watts <= 0.5 => "AXIAL-12.7",
                // One watt and no body on record: the resistors of
                // carbon and of metal film sold for a watt are mostly
                // 11 to 12.5 mm long and up to 5 mm across, which
                // leaves no room to bend the leads to 15.24 mm. The one
                // `AXIAL-15.24` is held to is its maker's small one, and
                // is for a part whose record states a body that small.
                // Ours.
                watts if watts <= 2.0 => "AXIAL-20.32",
                watts if watts <= 3.0 => "AXIAL-25.4",
                _ => "AXIAL-30.48",
            };
            (footprint, by)
        }
        "capacitor" | "capacitor_polarized" => {
            let farads = farads().unwrap_or(100e-9);
            if kind == "capacitor_polarized" || farads > 2.2e-6 {
                // An electrolytic's can grows with what it stores and
                // with the voltage it is for, as a maker's table has it.
                let (volts, by) = volts(USUAL_CAN_VOLTS);
                (can_named(can_across(farads, volts)), by)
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

    #[test]
    fn every_footprint_is_held_to_a_sheet_or_said_not_to_be() {
        for footprint in shipped() {
            let name = footprint.name.as_str();
            let wires = name.starts_with("WIRE-");
            assert_eq!(
                usize::from(sheet_of(name).is_some())
                    + usize::from(unverified(name).is_some())
                    + usize::from(wires),
                1,
                "{name} has a sheet, or is said to have none, and not both"
            );
        }
        for name in HELD
            .iter()
            .flat_map(|(names, _)| names.iter())
            .chain(NOT_HELD.iter().flat_map(|(names, _)| names.iter()))
        {
            assert!(shipped_named(name).is_some(), "{name} is no footprint");
        }
    }

    #[test]
    fn every_hole_takes_the_thickest_lead_its_sheet_has() {
        for footprint in shipped() {
            let Some(lead) = sheet_of(&footprint.name).and_then(|sheet| sheet.lead) else {
                continue;
            };
            for pad in &footprint.pads {
                // A TO-3's case is on its screws, which are no leads.
                if footprint.name == "TO-3" && pad.name == "3" {
                    continue;
                }
                assert!(
                    pad.drill >= lead + OVER_LEAD,
                    "{} pad {}: a hole of {} for a lead of {}",
                    footprint.name,
                    pad.name,
                    said(pad.drill),
                    said(lead)
                );
            }
        }
    }

    /// The figures a board is drilled by, as each sheet has them: read
    /// from the sheets, and written here apart from the footprints.
    #[test]
    fn the_holes_are_where_the_sheets_have_them() {
        let at = |name: &str, pad: &str| {
            let footprint = shipped_named(name).unwrap();
            let found: Vec<[i32; 2]> = footprint.pads_named(pad).map(|pad| pad.at).collect();
            assert_eq!(found.len(), 1, "{name} pad {pad}");
            found[0]
        };
        let drill = |name: &str, pad: &str| {
            shipped_named(name)
                .unwrap()
                .pads_named(pad)
                .next()
                .unwrap()
                .drill
        };
        let away = |a: [i32; 2], b: [i32; 2]| {
            f64::from(a[0] - b[0]).hypot(f64::from(a[1] - b[1])).round() as i32
        };
        // Taiwan Alpha, RV16AF: the shaft from the row of pins, by the
        // terminal; pins 5 mm apart in holes of 1.2 mm.
        for (name, shaft) in [
            ("POT-16", 16_000),
            ("POT-16-40", 13_600),
            ("POT-16-30", 10_900),
        ] {
            let footprint = shipped_named(name).unwrap();
            let panel = footprint.panel.unwrap();
            assert_eq!(panel[2], 7_500, "{name}");
            assert_eq!(at(name, "2")[1] - panel[1], shaft, "{name}");
            assert_eq!(at(name, "2")[0], panel[0], "{name}");
            assert_eq!(away(at(name, "1"), at(name, "2")), 5_000, "{name}");
            assert_eq!(away(at(name, "3"), at(name, "2")), 5_000, "{name}");
            assert_eq!(drill(name, "1"), 1_200, "{name}");
            // Seen with the shaft towards you the pins run 1 to 3 from
            // the left; one that is behind the board is seen from
            // behind, and they run from the right.
            let behind = footprint.through_board();
            assert_eq!(behind, name == "POT-16-30");
            assert_eq!(at(name, "1")[0] < at(name, "3")[0], !behind, "{name}");
        }
        // The one behind the board: a hole for the bush, and one of 3 mm
        // for the tab 7.5 mm beside it, to the left seen from the front.
        let front = shipped_named("POT-16-30").unwrap();
        assert_eq!(front.holes, [[0, -10_900, 7_500], [7_500, -10_900, 3_000]]);
        // Taiwan Alpha, RD901F-40: the shaft and the lugs 7.5 mm from
        // pins that are 2.5 mm apart in holes of 1 mm.
        let small = shipped_named("POT-9").unwrap();
        assert_eq!(small.panel.unwrap()[..2], [0, -7_500]);
        assert_eq!(away(at("POT-9", "1"), at("POT-9", "3")), 5_000);
        assert_eq!(drill("POT-9", "2"), 1_000);
        let lugs: Vec<[i32; 2]> = small.pads_named("M").map(|pad| pad.at).collect();
        assert_eq!(lugs, [[-4_800, -7_500], [4_800, -7_500]]);
        // Belton's sockets for a board: the circle the holes are on.
        for (name, pins, circle, hole, step) in [
            ("NOVAL", 9, 21_000, 1_800, 36.0_f64),
            ("OCTAL", 8, 17_200, 1_600, 45.0),
        ] {
            let footprint = shipped_named(name).unwrap();
            assert_eq!(footprint.pads.len(), pins);
            for pad in &footprint.pads {
                assert!((away(pad.at, [0, 0]) - circle / 2).abs() <= 1, "{name}");
                assert_eq!(pad.drill, hole, "{name}");
            }
            let chord = (f64::from(circle) * (step.to_radians() / 2.0).sin()).round() as i32;
            for pair in footprint.pads.windows(2) {
                assert!((away(pair[0].at, pair[1].at) - chord).abs() <= 2, "{name}");
            }
        }
        // The gap of a noval socket is two steps wide.
        let noval = shipped_named("NOVAL").unwrap();
        let wide = (21_000.0 * 36.0_f64.to_radians().sin()).round() as i32;
        assert!((away(noval.pads[0].at, noval.pads[8].at) - wide).abs() <= 2);
        // E-Switch, 100 series: holes of 1.85 mm, 4.7 mm apart, and a
        // bush of a quarter of an inch.
        assert_eq!(drill("TOGGLE-3", "2"), 1_850);
        assert_eq!(away(at("TOGGLE-3", "1"), at("TOGGLE-3", "2")), 4_700);
        assert_eq!(
            shipped_named("TOGGLE-3").unwrap().panel.unwrap(),
            [0, 0, 6_350]
        );
        // Kingbright's lamps: holes of 0.9 mm, 2.54 mm apart.
        for name in ["LED-3", "LED-5"] {
            assert_eq!(drill(name, "1"), 900);
            assert_eq!(away(at(name, "1"), at(name, "2")), 2_540);
        }
        // Between two leads, as each sheet has it.
        for (name, apart) in [
            ("TO-92", 2_540),
            ("TO-220", 2_540),
            ("TO-247", 5_460),
            ("DIP-8", 2_540),
            ("BOX-5", 5_000),
            ("BOX-7.5", 7_500),
            ("BOX-27.5", 27_500),
            ("RADIAL-5", 2_000),
            ("RADIAL-6.3", 2_500),
            ("RADIAL-8", 3_500),
            ("RADIAL-10", 5_000),
            ("RADIAL-12.5", 5_000),
            ("RADIAL-16", 7_500),
            ("RADIAL-18", 7_500),
            ("RADIAL-22", 10_000),
            ("RADIAL-35", 10_000),
            ("CHOKE-8", 5_000),
        ] {
            assert_eq!(away(at(name, "1"), at(name, "2")), apart, "{name}");
        }
        assert_eq!(drill("RADIAL-22", "1"), 2_000);
        // A package's two rows are 7.62 mm apart.
        assert_eq!(away(at("DIP-8", "1"), at("DIP-8", "8")), 7_620);
        // A TO-3: its leads 10.92 mm apart, 16.89 mm from a screw as the
        // sheet measures it, along the line of the two screws, which are
        // 30.15 mm apart.
        let can = shipped_named("TO-3").unwrap();
        let screws: Vec<[i32; 2]> = can.pads_named("3").map(|pad| pad.at).collect();
        assert_eq!(away(screws[0], screws[1]), 30_150);
        assert_eq!(away(at("TO-3", "1"), at("TO-3", "2")), 10_920);
        assert_eq!(screws[1][0] - at("TO-3", "1")[0], 16_890);
    }

    #[test]
    fn a_potentiometer_s_package_says_its_terminal() {
        assert_eq!(
            of_package("potentiometer", "16 mm, solder lugs or PCB"),
            Some("POT-16")
        );
        assert_eq!(
            of_package("potentiometer", "16 mm, RV16AF-41"),
            Some("POT-16")
        );
        assert_eq!(
            of_package("potentiometer", "16 mm, RV16AF-40"),
            Some("POT-16-40")
        );
        assert_eq!(
            of_package("potentiometer", "16 mm, RV16AF-30"),
            Some("POT-16-30")
        );
        assert_eq!(of_package("potentiometer", "POT-16-30"), Some("POT-16-30"));
    }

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
        // Nine pins on a circle of 21 mm, a tenth of a turn apart:
        // neighbours are 21 sin 18 degrees = 6.489 mm apart, and the gap
        // leaves the first and the last twice as many degrees.
        let chord = |degrees: f64| 21.0 * (degrees / 2.0).to_radians().sin();
        assert!((apart("NOVAL", 0, 1) - chord(36.0)).abs() < 0.002);
        assert!((apart("NOVAL", 0, 8) - chord(72.0)).abs() < 0.002);
        // Eight on 17.2 mm, an eighth of a turn apart all the way round.
        let chord = |degrees: f64| 17.2 * (degrees / 2.0).to_radians().sin();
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
        // Half again what the supply gives is over any can the table
        // has: the row for 450 V, for more, which is one that snaps in.
        assert_eq!(of("capacitor", Some("50u"), 470.0), Some("RADIAL-30"));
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
