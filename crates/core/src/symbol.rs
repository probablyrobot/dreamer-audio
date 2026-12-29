//! The symbol library: a drawing for every kind of component, as data.
//!
//! One grid. A symbol's pins are on grid points, its outline is paths in
//! grid units, and everything is drawn with one stroke weight. The origin
//! is the point a component's `at` names. `y` grows downwards, as on a
//! screen, and a rotation is counter-clockwise.
//!
//! The resistor is the ANSI zigzag, as on the guitar amplifier and pedal
//! schematics these circuits come from.

use serde::Serialize;

/// The stroke weight of every line, in grid units.
pub const STROKE: f64 = 0.16;
/// The height of a reference (`R1`), in grid units.
pub const REFERENCE_TEXT: f64 = 1.1;
/// The height of a value (`4.7k`), in grid units.
pub const VALUE_TEXT: f64 = 0.95;

/// The four rotations, in degrees counter-clockwise.
pub const ROTATIONS: [u16; 4] = [0, 90, 180, 270];

/// A point turned counter-clockwise about the origin by a multiple of 90
/// degrees.
pub fn rotated(point: [f64; 2], rot: u16) -> [f64; 2] {
    let [x, y] = point;
    match rot % 360 {
        90 => [y, -x],
        180 => [-x, -y],
        270 => [-y, x],
        _ => [x, y],
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pin {
    pub name: &'static str,
    pub x: i32,
    pub y: i32,
}

/// One path of the outline, in SVG path syntax with absolute commands
/// only (`M L H V A Q Z`), stroked, and filled if `fill` says so.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stroke {
    pub d: String,
    pub fill: bool,
}

/// Where a label goes, in the coordinates of the rotated symbol. The text
/// is always upright; `anchor` is which end of it the point is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Label {
    pub x: f64,
    pub y: f64,
    pub anchor: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Labels {
    pub reference: Label,
    pub value: Label,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Symbol {
    pub id: &'static str,
    /// What it is, for a person.
    pub name: &'static str,
    /// The kinds of component it draws. Empty for what is not a component:
    /// grounds, rails, jacks, the speaker, the probe, and switches drawn
    /// whole.
    pub kinds: Vec<&'static str>,
    pub pins: Vec<Pin>,
    pub outline: Vec<Stroke>,
    /// `[left, top, right, bottom]` of the unrotated drawing, pins included.
    pub bounds: [f64; 4],
    /// The labels for each of [`ROTATIONS`], in that order.
    pub labels: [Labels; 4],
}

impl Symbol {
    /// Where a pin is when the symbol is rotated.
    pub fn pin_at(&self, pin: &Pin, rot: u16) -> [f64; 2] {
        rotated([f64::from(pin.x), f64::from(pin.y)], rot)
    }

    /// `[left, top, right, bottom]` when the symbol is rotated.
    pub fn bounds_at(&self, rot: u16) -> [f64; 4] {
        let [l, t, r, b] = self.bounds;
        let [x1, y1] = rotated([l, t], rot);
        let [x2, y2] = rotated([r, b], rot);
        [x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)]
    }
}

/// The points a path passes through: where each command ends. Fails on
/// anything but the commands a symbol may use.
pub fn vertices(d: &str) -> Result<Vec<[f64; 2]>, String> {
    let mut tokens: Vec<String> = Vec::new();
    for c in d.chars() {
        if c.is_ascii_alphabetic() {
            tokens.push(c.to_string());
        } else if c == '-'
            || tokens
                .last()
                .is_none_or(|t| t.starts_with(char::is_alphabetic))
        {
            if !(c.is_whitespace() || c == ',') {
                tokens.push(c.to_string());
            }
        } else if c.is_whitespace() || c == ',' {
            tokens.push(String::new());
        } else if let Some(last) = tokens.last_mut() {
            last.push(c);
        }
    }
    tokens.retain(|token| !token.is_empty());

    let mut points = Vec::new();
    let (mut at, mut start) = ([0.0, 0.0], [0.0, 0.0]);
    let mut tokens = tokens.into_iter();
    while let Some(command) = tokens.next() {
        let mut take = |count: usize| -> Result<Vec<f64>, String> {
            (0..count)
                .map(|_| {
                    let token = tokens
                        .next()
                        .ok_or(format!("`{d}` ends inside {command}"))?;
                    token
                        .parse()
                        .map_err(|_| format!("`{token}` in `{d}` is not a number"))
                })
                .collect()
        };
        match command.as_str() {
            "M" => {
                let p = take(2)?;
                at = [p[0], p[1]];
                start = at;
            }
            "L" => {
                let p = take(2)?;
                at = [p[0], p[1]];
            }
            "H" => at[0] = take(1)?[0],
            "V" => at[1] = take(1)?[0],
            "A" => {
                let p = take(7)?;
                at = [p[5], p[6]];
            }
            "Q" => {
                let p = take(4)?;
                at = [p[2], p[3]];
            }
            "Z" => at = start,
            other => return Err(format!("`{other}` in `{d}` is not a command a symbol uses")),
        }
        points.push(at);
    }
    Ok(points)
}

/// A number as a path writes it.
pub(crate) fn n(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// A circle, as four arcs, so its extremes are points of the path.
fn circle(cx: f64, cy: f64, r: f64) -> String {
    let arc = |x: f64, y: f64| format!("A{0} {0} 0 0 1 {1} {2}", n(r), n(x), n(y));
    format!(
        "M{} {}{}{}{}{}",
        n(cx - r),
        n(cy),
        arc(cx, cy - r),
        arc(cx + r, cy),
        arc(cx, cy + r),
        arc(cx - r, cy)
    )
}

/// An arrowhead with its tip at `tip`, pointing along `direction`.
fn arrow(tip: [f64; 2], direction: [f64; 2]) -> String {
    let length = direction[0].hypot(direction[1]);
    let (dx, dy) = (direction[0] / length, direction[1] / length);
    let base = [tip[0] - dx * 0.6, tip[1] - dy * 0.6];
    let (px, py) = (-dy * 0.25, dx * 0.25);
    format!(
        "M{} {}L{} {}L{} {}Z",
        n(tip[0]),
        n(tip[1]),
        n(base[0] + px),
        n(base[1] + py),
        n(base[0] - px),
        n(base[1] - py)
    )
}

/// Turns of a winding, each one grid step long, from `(x, y)`: along x
/// bulging up, or along y bulging towards `side` (1 right, -1 left).
fn winding(x: f64, y: f64, turns: u32, vertical: bool, side: f64) -> String {
    let mut d = String::new();
    for turn in 0..turns {
        let t = f64::from(turn);
        if vertical {
            let sweep = if side > 0.0 { 1 } else { 0 };
            d.push_str(&format!(
                "A0.5 0.5 0 0 {sweep} {} {}A0.5 0.5 0 0 {sweep} {} {}",
                n(x + side * 0.5),
                n(y + t + 0.5),
                n(x),
                n(y + t + 1.0)
            ));
        } else {
            d.push_str(&format!(
                "A0.5 0.5 0 0 1 {} {}A0.5 0.5 0 0 1 {} {}",
                n(x + t + 0.5),
                n(y - 0.5),
                n(x + t + 1.0),
                n(y)
            ));
        }
    }
    d
}

struct Builder {
    symbol: Symbol,
    placed: [Option<Labels>; 4],
}

fn symbol(id: &'static str, name: &'static str, kinds: &[&'static str]) -> Builder {
    let nowhere = Label {
        x: 0.0,
        y: 0.0,
        anchor: "middle",
    };
    Builder {
        symbol: Symbol {
            id,
            name,
            kinds: kinds.to_vec(),
            pins: Vec::new(),
            outline: Vec::new(),
            bounds: [0.0; 4],
            labels: [Labels {
                reference: nowhere,
                value: nowhere,
            }; 4],
        },
        placed: [None; 4],
    }
}

impl Builder {
    fn pin(mut self, name: &'static str, x: i32, y: i32) -> Self {
        self.symbol.pins.push(Pin { name, x, y });
        self
    }

    fn line(mut self, d: impl Into<String>) -> Self {
        self.symbol.outline.push(Stroke {
            d: d.into(),
            fill: false,
        });
        self
    }

    fn fill(mut self, d: impl Into<String>) -> Self {
        self.symbol.outline.push(Stroke {
            d: d.into(),
            fill: true,
        });
        self
    }

    /// Labels placed by hand for one rotation, where the rule would put
    /// them on a lead: `(x, y, anchor)` for the reference and the value.
    fn labels(
        mut self,
        rot: u16,
        reference: (f64, f64, &'static str),
        value: (f64, f64, &'static str),
    ) -> Self {
        let label = |(x, y, anchor)| Label { x, y, anchor };
        self.placed[usize::from(rot / 90)] = Some(Labels {
            reference: label(reference),
            value: label(value),
        });
        self
    }

    fn done(mut self) -> Symbol {
        let pins = self
            .symbol
            .pins
            .iter()
            .map(|pin| [f64::from(pin.x), f64::from(pin.y)]);
        let drawn = self
            .symbol
            .outline
            .iter()
            .flat_map(|stroke| vertices(&stroke.d).expect("a symbol's own path"));
        let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for [x, y] in pins.chain(drawn) {
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x),
                bounds[3].max(y),
            ];
        }
        self.symbol.bounds = bounds;
        for (index, rot) in ROTATIONS.into_iter().enumerate() {
            self.symbol.labels[index] =
                self.placed[index].unwrap_or_else(|| place(&self.symbol, rot));
        }
        self.symbol
    }
}

/// Where the labels go when nobody said: on sides of the drawing that have
/// no pins, so no text lies on a wire.
fn place(symbol: &Symbol, rot: u16) -> Labels {
    let [left, top, right, bottom] = symbol.bounds_at(rot);
    let pins: Vec<[f64; 2]> = symbol
        .pins
        .iter()
        .map(|pin| symbol.pin_at(pin, rot))
        .collect();
    let free = |on: &dyn Fn(&[f64; 2]) -> bool| !pins.iter().any(on);
    let top_free = free(&|p| p[1] <= top + 0.01);
    let bottom_free = free(&|p| p[1] >= bottom - 0.01);
    let right_free = free(&|p| p[0] >= right - 0.01);
    let left_free = free(&|p| p[0] <= left + 0.01);
    let (cx, cy) = ((left + right) / 2.0, (top + bottom) / 2.0);
    let label = |x, y, anchor| Label { x, y, anchor };
    let pair = |reference, value| Labels { reference, value };
    if top_free && bottom_free {
        pair(
            label(cx, top - 0.8, "middle"),
            label(cx, bottom + 0.9, "middle"),
        )
    } else if right_free {
        pair(
            label(right + 0.5, cy - 0.65, "start"),
            label(right + 0.5, cy + 0.65, "start"),
        )
    } else if left_free {
        pair(
            label(left - 0.5, cy - 0.65, "end"),
            label(left - 0.5, cy + 0.65, "end"),
        )
    } else if bottom_free {
        pair(
            label(cx, bottom + 0.9, "middle"),
            label(cx, bottom + 2.2, "middle"),
        )
    } else if top_free {
        pair(
            label(cx, top - 2.1, "middle"),
            label(cx, top - 0.8, "middle"),
        )
    } else {
        // Pins on every side: in the corners to the right of the middle.
        let x = cx + (right - left) / 4.0;
        pair(
            label(x, top + 0.4, "start"),
            label(x, bottom - 0.4, "start"),
        )
    }
}

const ZIGZAG: &str = "M-3 0H-1.8L-1.5 -0.6L-0.9 0.6L-0.3 -0.6L0.3 0.6L0.9 -0.6L1.5 0.6L1.8 0H3";
const DASHES: [f64; 6] = [-1.1, -0.6, -0.25, 0.25, 0.6, 1.1];

/// A tube's grid: three dashes at height `y`.
fn grid(y: f64) -> String {
    DASHES
        .chunks(2)
        .map(|dash| format!("M{} {}H{}", n(dash[0]), n(y), n(dash[1])))
        .collect()
}

fn bjt(id: &'static str, name: &'static str, npn: bool) -> Symbol {
    // The emitter's arrow points out of an NPN and into a PNP.
    let along = [1.3, 0.8];
    let head = if npn {
        arrow([0.9, 1.138], along)
    } else {
        arrow([-0.15, 0.492], [-along[0], -along[1]])
    };
    symbol(id, name, &[id])
        .pin("c", 1, -2)
        .pin("b", -2, 0)
        .pin("e", 1, 2)
        .line(circle(0.25, 0.0, 1.45))
        .line("M-2 0H-0.3M-0.3 -0.9V0.9")
        .line("M-0.3 -0.4L1 -1.2V-2")
        .line("M-0.3 0.4L1 1.2V2")
        .fill(head)
        .done()
}

fn jfet(id: &'static str, name: &'static str, n_channel: bool) -> Symbol {
    let head = if n_channel {
        arrow([-0.3, 0.0], [1.0, 0.0])
    } else {
        arrow([-1.2, 0.0], [-1.0, 0.0])
    };
    symbol(id, name, &[id])
        .pin("d", 1, -2)
        .pin("g", -2, 0)
        .pin("s", 1, 2)
        .line(circle(0.25, 0.0, 1.45))
        .line("M-2 0H-0.3M-0.3 -0.9V0.9")
        .line("M-0.3 -0.6H1V-2")
        .line("M-0.3 0.6H1V2")
        .fill(head)
        .done()
}

fn mosfet(id: &'static str, name: &'static str, n_channel: bool) -> Symbol {
    let head = if n_channel {
        arrow([-0.3, 0.0], [-1.0, 0.0])
    } else {
        arrow([0.55, 0.0], [1.0, 0.0])
    };
    symbol(id, name, &[id])
        .pin("d", 1, -2)
        .pin("g", -2, 0)
        .pin("s", 1, 2)
        .line(circle(0.25, 0.0, 1.45))
        .line("M-2 0H-0.65M-0.65 -0.8V0.8")
        .line("M-0.3 -0.95V-0.45M-0.3 -0.25V0.25M-0.3 0.45V0.95")
        .line("M-0.3 -0.7H1V-2")
        .line("M-0.3 0.7H1V2")
        .line("M-0.3 0H1V0.7")
        .fill(head)
        .done()
}

fn opamp(id: &'static str, name: &'static str, supplies: bool) -> Symbol {
    let mut builder = symbol(id, name, if supplies { &["opamp"] } else { &[] })
        .pin("-", -3, -1)
        .pin("+", -3, 1)
        .pin("out", 3, 0)
        .line("M-2 -2V2L2 0Z")
        .line("M-3 -1H-2M-3 1H-2M2 0H3")
        .line("M-1.75 -1H-1.25")
        .line("M-1.75 1H-1.25M-1.5 0.75V1.25")
        .labels(0, (1.0, -1.8, "start"), (1.0, 1.8, "start"))
        .labels(90, (1.0, -2.6, "start"), (1.5, -1.3, "start"))
        .labels(180, (-1.0, -1.8, "end"), (-1.0, 1.8, "end"))
        .labels(270, (1.0, 2.6, "start"), (1.5, 1.3, "start"));
    if supplies {
        builder = builder
            .pin("v+", 0, -2)
            .pin("v-", 0, 2)
            .line("M0 -2V-1M0 2V1");
    }
    builder.done()
}

fn triode(id: &'static str, name: &'static str, heater: bool) -> Symbol {
    let mut builder = symbol(id, name, if heater { &[] } else { &["triode"] })
        .pin("p", 0, -3)
        .pin("g", -3, 0)
        .pin("k", -1, 3)
        .line(circle(0.0, 0.0, 2.0))
        .line("M0 -3V-1.1M-0.9 -1.1H0.9")
        .line(format!("M-3 0H-1.1{}", grid(0.0)))
        .line("M-1 3V1.1H0.9");
    if heater {
        builder = builder
            .pin("h1", 0, 3)
            .pin("h2", 1, 3)
            .line("M0 3V1.8L0.5 1.5L1 1.8V3");
    }
    builder.done()
}

/// A pentode. Without a pin for it, the suppressor is tied to the cathode
/// inside the envelope, as in the output tubes these amplifiers use.
fn pentode(id: &'static str, name: &'static str, suppressor: bool, heater: bool) -> Symbol {
    let plain = !suppressor && !heater;
    let mut builder = symbol(id, name, if plain { &["pentode"] } else { &[] })
        .pin("p", 0, -4)
        .pin("g2", -3, 0)
        .pin("g1", -3, 1)
        .pin("k", -1, 4)
        .line(circle(0.0, 0.0, 2.5))
        .line("M0 -4V-1.7M-0.9 -1.7H0.9")
        .line(grid(-1.0))
        .line(format!("M-3 0H-1.1{}", grid(0.0)))
        .line(format!("M-3 1H-1.1{}", grid(1.0)))
        .line("M-1 4V1.8H0.9");
    builder = if suppressor {
        builder.pin("g3", 3, -1).line("M1.1 -1H3")
    } else {
        builder.line("M1.1 -1H1.6V1.8H0.9")
    };
    if heater {
        builder = builder
            .pin("h1", 0, 4)
            .pin("h2", 1, 4)
            .line("M0 4V2.3L0.5 2L1 2.3V4");
    }
    builder.done()
}

fn rectifier(id: &'static str, name: &'static str, heater: bool) -> Symbol {
    let mut builder = symbol(id, name, if heater { &[] } else { &["rectifier_tube"] })
        .pin("p1", -1, -3)
        .pin("p2", 1, -3)
        .pin("k", -1, 3)
        .line(circle(0.0, 0.0, 2.0))
        .line("M-1 -3V-0.9M-1.5 -0.9H-0.5")
        .line("M1 -3V-0.9M0.5 -0.9H1.5")
        .line("M-1 3V1.1H1.2");
    if heater {
        builder = builder
            .pin("h1", 0, 3)
            .pin("h2", 1, 3)
            .line("M0 3V1.8L0.5 1.5L1 1.8V3");
    }
    builder.done()
}

fn transformer(
    id: &'static str,
    name: &'static str,
    primary_tap: bool,
    secondary_tap: bool,
) -> Symbol {
    let plain = !primary_tap && !secondary_tap;
    let mut builder = symbol(id, name, if plain { &["transformer"] } else { &[] })
        .pin("p1", -2, -2)
        .pin("p2", -2, 2)
        .pin("s1", 2, -2)
        .pin("s2", 2, 2)
        .line(format!("M-2 -2H-1{}H-2", winding(-1.0, -2.0, 4, true, 1.0)))
        .line(format!("M2 -2H1{}H2", winding(1.0, -2.0, 4, true, -1.0)))
        .line("M-0.15 -2V2M0.15 -2V2")
        // Pins at every corner: between them, clear of the windings.
        .labels(0, (0.0, -2.9, "middle"), (0.0, 2.9, "middle"))
        .labels(90, (2.7, -0.65, "start"), (2.7, 0.65, "start"))
        .labels(180, (0.0, -2.9, "middle"), (0.0, 2.9, "middle"))
        .labels(270, (2.7, -0.65, "start"), (2.7, 0.65, "start"));
    if primary_tap {
        builder = builder.pin("pct", -2, 0).line("M-2 0H-1");
    }
    if secondary_tap {
        builder = builder.pin("sct", 2, 0).line("M2 0H1");
    }
    builder.done()
}

/// One pole of a switch at height `y`: the common on the left, two
/// contacts on the right, the lever on the upper one.
fn pole(y: f64) -> Vec<String> {
    vec![
        format!(
            "M-2 {0}H-1.2M2 {1}H1.2M2 {2}H1.2",
            n(y),
            n(y - 1.0),
            n(y + 1.0)
        ),
        circle(-1.0, y, 0.2),
        circle(1.0, y - 1.0, 0.2),
        circle(1.0, y + 1.0, 0.2),
        format!("M-0.82 {}L0.82 {}", n(y - 0.09), n(y - 0.91)),
    ]
}

fn switch(
    id: &'static str,
    name: &'static str,
    pins: [[&'static str; 3]; 3],
    poles: usize,
) -> Symbol {
    let mut builder = symbol(id, name, if poles == 1 { &["switch_spdt"] } else { &[] });
    let first = -2.0 * (poles as f64 - 1.0);
    for (index, names) in pins.iter().take(poles).enumerate() {
        let y = first + 4.0 * index as f64;
        let row = y as i32;
        builder = builder
            .pin(names[0], -2, row)
            .pin(names[1], 2, row - 1)
            .pin(names[2], 2, row + 1);
        for d in pole(y) {
            builder = builder.line(d);
        }
        // The dashed link that says the poles move together.
        if index > 0 {
            let dashes: String = (0..5)
                .map(|dash| {
                    let top = y - 4.4 + 0.75 * f64::from(dash);
                    format!("M0 {}V{}", n(top), n(top + 0.4))
                })
                .collect();
            builder = builder.line(dashes);
        }
    }
    builder.done()
}

/// Every symbol. The first one that lists a kind is the one a component
/// of that kind is drawn with.
pub fn library() -> Vec<Symbol> {
    let sign = "M-0.3 -0.75H0.3M0 -1.05V-0.45";
    vec![
        symbol("resistor", "Resistor", &["resistor"])
            .pin("1", -3, 0)
            .pin("2", 3, 0)
            .line(ZIGZAG)
            .done(),
        symbol("potentiometer", "Potentiometer", &["potentiometer"])
            .pin("1", -3, 0)
            .pin("2", 0, -2)
            .pin("3", 3, 0)
            .line(ZIGZAG)
            .line("M0 -2V-1.2")
            .fill(arrow([0.0, -0.62], [0.0, 1.0]))
            .done(),
        symbol("trimmer", "Trimmer", &["trimmer"])
            .pin("1", -3, 0)
            .pin("2", 0, -2)
            .pin("3", 3, 0)
            .line(ZIGZAG)
            .line("M0 -2V-0.85M-0.45 -0.85H0.45")
            .done(),
        symbol("capacitor", "Capacitor", &["capacitor"])
            .pin("1", -3, 0)
            .pin("2", 3, 0)
            .line("M-3 0H-0.3M-0.3 -1V1M0.3 -1V1M0.3 0H3")
            .done(),
        symbol(
            "capacitor_polarized",
            "Polarized capacitor",
            &["capacitor_polarized"],
        )
        .pin("+", -3, 0)
        .pin("-", 3, 0)
        .line("M-3 0H-0.3M-0.3 -1V1M0.35 0H3")
        .line("M0.7 -1Q0 0 0.7 1")
        .line("M-1.5 -0.75H-0.9M-1.2 -1.05V-0.45")
        .done(),
        symbol("inductor", "Inductor", &["inductor"])
            .pin("1", -3, 0)
            .pin("2", 3, 0)
            .line(format!("M-3 0H-2{}H3", winding(-2.0, 0.0, 4, false, 0.0)))
            .done(),
        transformer("transformer", "Transformer", false, false),
        transformer("transformer_output", "Output transformer", true, false),
        transformer("transformer_power", "Power transformer", false, true),
        transformer(
            "transformer_tapped",
            "Transformer with both centre taps",
            true,
            true,
        ),
        symbol("diode", "Diode", &["diode"])
            .pin("a", -3, 0)
            .pin("k", 3, 0)
            .line("M-3 0H-0.6M0.6 0H3M0.6 -0.8V0.8")
            .fill("M-0.6 -0.8V0.8L0.6 0Z")
            .done(),
        symbol("led", "LED", &["led"])
            .pin("a", -3, 0)
            .pin("k", 3, 0)
            .line("M-3 0H-0.6M0.6 0H3M0.6 -0.8V0.8")
            .fill("M-0.6 -0.8V0.8L0.6 0Z")
            .line("M0.1 -1.1L0.7 -1.7M0.9 -0.9L1.5 -1.5")
            .fill(arrow([0.95, -1.95], [1.0, -1.0]))
            .fill(arrow([1.75, -1.75], [1.0, -1.0]))
            .done(),
        symbol("zener", "Zener diode", &["zener"])
            .pin("a", -3, 0)
            .pin("k", 3, 0)
            .line("M-3 0H-0.6M0.6 0H3M0.25 -1.05L0.6 -0.8V0.8L0.95 1.05")
            .fill("M-0.6 -0.8V0.8L0.6 0Z")
            .done(),
        bjt("npn", "NPN transistor", true),
        bjt("pnp", "PNP transistor", false),
        jfet("jfet_n", "N-channel JFET", true),
        jfet("jfet_p", "P-channel JFET", false),
        mosfet("mosfet_n", "N-channel MOSFET", true),
        mosfet("mosfet_p", "P-channel MOSFET", false),
        opamp("opamp", "Op-amp", true),
        opamp("opamp_section", "Op-amp, a section of a dual", false),
        triode("triode", "Triode", false),
        triode("triode_heater", "Triode with heater", true),
        pentode("pentode", "Pentode", false, false),
        pentode("pentode_heater", "Pentode with heater", false, true),
        pentode("pentode_g3", "Pentode with suppressor pin", true, false),
        pentode(
            "pentode_g3_heater",
            "Pentode with suppressor pin and heater",
            true,
            true,
        ),
        rectifier("rectifier_tube", "Rectifier tube", false),
        rectifier("rectifier_tube_heater", "Rectifier tube with heater", true),
        symbol("switch_spst", "Switch, SPST", &["switch_spst"])
            .pin("1", -2, 0)
            .pin("2", 2, 0)
            .line("M-2 0H-1.2M2 0H1.2")
            .line(circle(-1.0, 0.0, 0.2))
            .line(circle(1.0, 0.0, 0.2))
            .line("M-0.82 -0.09L0.8 -0.85")
            .done(),
        switch("switch_spdt", "Switch, SPDT", [["c", "1", "2"]; 3], 1),
        switch(
            "switch_dpdt",
            "Switch, DPDT",
            [["ac", "a1", "a2"], ["bc", "b1", "b2"], ["", "", ""]],
            2,
        ),
        switch(
            "switch_3pdt",
            "Footswitch, 3PDT",
            [["ac", "a1", "a2"], ["bc", "b1", "b2"], ["cc", "c1", "c2"]],
            3,
        ),
        symbol("voltage_source", "Voltage source", &["voltage_source"])
            .pin("+", 0, -3)
            .pin("-", 0, 3)
            .line(circle(0.0, 0.0, 1.5))
            .line("M0 -3V-1.5M0 1.5V3")
            .line(sign)
            .line("M-0.3 0.75H0.3")
            .done(),
        symbol("current_source", "Current source", &["current_source"])
            .pin("+", 0, -3)
            .pin("-", 0, 3)
            .line(circle(0.0, 0.0, 1.5))
            .line("M0 -3V-1.5M0 1.5V3M0 0.9V-0.4")
            .fill(arrow([0.0, -0.95], [0.0, -1.0]))
            .done(),
        symbol("jack", "Jack", &[])
            .pin("tip", 2, -1)
            .pin("sleeve", 2, 1)
            .line("M2 -1H0.2L-0.35 -0.45L-0.9 -1")
            .line("M2 1H-1.5V-1.3")
            .line("M-1.9 -1.3H-1.5M-1.9 -1.3V0.4H-1.5")
            .done(),
        symbol("speaker", "Speaker", &[])
            .pin("+", -2, -1)
            .pin("-", -2, 1)
            .line("M-2 -1H-1M-2 1H-1")
            .line("M-1 -1.3H-0.2V1.3H-1Z")
            .line("M-0.2 -1.3L1.2 -2.3V2.3L-0.2 1.3")
            .done(),
        symbol("ground", "Signal ground", &[])
            .pin("1", 0, 0)
            .line("M0 0V1M-0.9 1H0.9M-0.55 1.4H0.55M-0.2 1.8H0.2")
            .done(),
        symbol("ground_chassis", "Chassis ground", &[])
            .pin("1", 0, 0)
            .line("M0 0V1M-0.9 1H0.9")
            .line("M-0.9 1L-1.25 1.6M-0.3 1L-0.65 1.6M0.3 1L-0.05 1.6M0.9 1L0.55 1.6")
            .done(),
        symbol("rail", "Supply rail", &[])
            .pin("1", 0, 0)
            .line("M0 0V-1M-0.8 -1H0.8")
            .done(),
        symbol("probe", "Probe", &[])
            .pin("1", 0, 0)
            .line("M0 0L0.8 -0.8")
            .line(circle(1.22, -1.22, 0.6))
            .done(),
    ]
}

/// Which symbol a component of this kind is drawn with when it uses
/// these of the pins its kind may have: the one that draws them all. A
/// heater is drawn whole where either of its ends is used. A test goes
/// through every kind with every set of its optional pins, so that no
/// pin a circuit may use is left without a place in the drawing.
pub fn drawn_as(kind: &str, has: impl Fn(&str) -> bool) -> &str {
    let heater = has("h1") || has("h2");
    match kind {
        "transformer" => match (has("pct"), has("sct")) {
            (true, true) => "transformer_tapped",
            (true, false) => "transformer_output",
            (false, true) => "transformer_power",
            (false, false) => kind,
        },
        "triode" if heater => "triode_heater",
        "pentode" => match (has("g3"), heater) {
            (true, true) => "pentode_g3_heater",
            (true, false) => "pentode_g3",
            (false, true) => "pentode_heater",
            (false, false) => kind,
        },
        "rectifier_tube" if heater => "rectifier_tube_heater",
        _ => kind,
    }
}

/// The symbol a component of this kind is drawn with.
pub fn symbol_for(kind: &str) -> Option<Symbol> {
    library()
        .into_iter()
        .find(|symbol| symbol.kinds.contains(&kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circuit::kinds;

    fn near(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    #[test]
    fn every_pin_of_every_symbol_is_on_the_grid_in_all_rotations() {
        for symbol in library() {
            assert!(!symbol.pins.is_empty(), "{} has no pins", symbol.id);
            for rot in ROTATIONS {
                let mut taken: Vec<[f64; 2]> = Vec::new();
                for pin in &symbol.pins {
                    let at = symbol.pin_at(pin, rot);
                    assert!(
                        at[0].fract() == 0.0 && at[1].fract() == 0.0,
                        "{}.{} is off the grid at {rot} degrees: {at:?}",
                        symbol.id,
                        pin.name
                    );
                    assert!(
                        !taken.iter().any(|other| near(*other, at)),
                        "{}: two pins at {at:?}",
                        symbol.id
                    );
                    taken.push(at);
                }
            }
        }
    }

    #[test]
    fn rotation_is_counter_clockwise_on_a_screen() {
        // Right becomes up, up becomes left.
        assert_eq!(rotated([1.0, 0.0], 90), [0.0, -1.0]);
        assert_eq!(rotated([0.0, -1.0], 90), [-1.0, 0.0]);
        assert_eq!(rotated([2.0, 3.0], 180), [-2.0, -3.0]);
        assert_eq!(rotated(rotated([2.0, 3.0], 90), 270), [2.0, 3.0]);
        assert_eq!(rotated([2.0, 3.0], 360), [2.0, 3.0]);
    }

    #[test]
    fn a_line_ends_on_every_pin_and_nothing_is_drawn_outside_the_bounds() {
        for symbol in library() {
            let drawn: Vec<[f64; 2]> = symbol
                .outline
                .iter()
                .flat_map(|stroke| vertices(&stroke.d).unwrap())
                .collect();
            for pin in &symbol.pins {
                let at = [f64::from(pin.x), f64::from(pin.y)];
                assert!(
                    drawn.iter().any(|point| near(*point, at)),
                    "{}: nothing is drawn to pin {}",
                    symbol.id,
                    pin.name
                );
            }
            let [left, top, right, bottom] = symbol.bounds;
            assert!(left < right || top < bottom, "{}", symbol.id);
            // No symbol is larger than a 3PDT switch.
            assert!(
                right - left <= 6.0 && bottom - top <= 11.0,
                "{}: {:?}",
                symbol.id,
                symbol.bounds
            );
        }
    }

    #[test]
    fn every_kind_of_component_has_a_symbol_with_its_pins() {
        for kind in kinds() {
            let symbol =
                symbol_for(kind.name).unwrap_or_else(|| panic!("no symbol for {}", kind.name));
            let mut pins: Vec<&str> = symbol.pins.iter().map(|pin| pin.name).collect();
            let mut wanted: Vec<&str> = kind.pins.to_vec();
            pins.sort_unstable();
            wanted.sort_unstable();
            assert_eq!(pins, wanted, "{}", kind.name);
        }
        // The variants add only pins the kind may have.
        let variants = [
            ("transformer_output", "transformer"),
            ("transformer_power", "transformer"),
            ("transformer_tapped", "transformer"),
            ("triode_heater", "triode"),
            ("pentode_heater", "pentode"),
            ("pentode_g3", "pentode"),
            ("pentode_g3_heater", "pentode"),
            ("rectifier_tube_heater", "rectifier_tube"),
        ];
        let library = library();
        for (id, kind) in variants {
            let symbol = library.iter().find(|symbol| symbol.id == id).unwrap();
            let kind = crate::circuit::kind_named(kind).unwrap();
            for pin in &symbol.pins {
                assert!(kind.has_pin(pin.name), "{id}: {}", pin.name);
            }
            for pin in kind.pins {
                assert!(
                    symbol.pins.iter().any(|p| p.name == *pin),
                    "{id} lacks {pin}"
                );
            }
        }
        // Whichever of the pins its kind may have a component uses, the
        // symbol it is drawn with has them: every set of them, for
        // every kind.
        for kind in kinds() {
            let optional = kind.optional_pins;
            for set in 0..1_usize << optional.len() {
                let used: Vec<&str> = optional
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| set >> at & 1 == 1)
                    .map(|(_, pin)| *pin)
                    .collect();
                let id = drawn_as(kind.name, |pin| used.contains(&pin));
                let symbol = library
                    .iter()
                    .find(|symbol| symbol.id == id)
                    .or_else(|| {
                        library
                            .iter()
                            .find(|symbol| symbol.kinds.contains(&kind.name))
                    })
                    .unwrap_or_else(|| panic!("no symbol {id}"));
                for pin in kind.pins.iter().chain(&used) {
                    assert!(
                        symbol.pins.iter().any(|drawn| drawn.name == *pin),
                        "{} with {used:?} is drawn as {id}, which has no pin {pin}",
                        kind.name
                    );
                }
            }
        }
        // What the issue lists is all here.
        for id in [
            "switch_dpdt",
            "switch_3pdt",
            "jack",
            "ground",
            "ground_chassis",
            "rail",
            "speaker",
            "probe",
            "opamp_section",
        ] {
            assert!(library.iter().any(|symbol| symbol.id == id), "{id}");
        }
        let mut ids: Vec<&str> = library.iter().map(|symbol| symbol.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), library.len());
    }

    #[test]
    fn labels_are_beside_the_drawing_and_never_on_a_pin() {
        for symbol in library() {
            for (index, rot) in ROTATIONS.into_iter().enumerate() {
                let labels = symbol.labels[index];
                for label in [labels.reference, labels.value] {
                    assert!(["start", "middle", "end"].contains(&label.anchor));
                    for pin in &symbol.pins {
                        let at = symbol.pin_at(pin, rot);
                        let away = (label.x - at[0]).hypot(label.y - at[1]);
                        assert!(
                            away >= 0.6,
                            "{} at {rot}: a label on pin {}",
                            symbol.id,
                            pin.name
                        );
                    }
                }
                assert!(
                    labels.reference != labels.value,
                    "{} at {rot}: both labels in one place",
                    symbol.id
                );
            }
        }
        // A resistor lying flat has its reference above and value below;
        // standing, both are to its right.
        let resistor = symbol_for("resistor").unwrap();
        assert!(resistor.labels[0].reference.y < 0.0 && resistor.labels[0].value.y > 0.0);
        assert_eq!(resistor.labels[1].reference.anchor, "start");
        assert!(resistor.labels[1].reference.x > 0.0 && resistor.labels[1].value.x > 0.0);
    }

    #[test]
    fn paths_use_only_the_commands_a_symbol_may() {
        assert_eq!(
            vertices("M-3 0H-1.8L-1.5 -0.6V1A0.5 0.5 0 0 1 2 2Q0 0 1 1Z").unwrap(),
            [
                [-3.0, 0.0],
                [-1.8, 0.0],
                [-1.5, -0.6],
                [-1.5, 1.0],
                [2.0, 2.0],
                [1.0, 1.0],
                [-3.0, 0.0]
            ]
        );
        assert!(vertices("M0 0l1 1").is_err());
        assert!(vertices("M0 0C1 1 2 2 3 3").is_err());
        assert!(vertices("M0").is_err());
        assert_eq!(n(-0.0001), "0");
        assert_eq!(n(1.50), "1.5");
    }
}
