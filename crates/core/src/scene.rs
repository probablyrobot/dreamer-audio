//! A circuit as a drawing: where every symbol, wire, dot, label and frame
//! goes, each as a piece of SVG with a key.
//!
//! The canvas draws these pieces and nothing of its own, and replaces only
//! the pieces whose text changed. A picture for a person or an agent is the
//! same pieces in one file. Coordinates are grid steps.
//!
//! A component that has no position yet is given one here, in a plain grid
//! by stage, so every circuit can be drawn. A pin that no wire reaches is
//! drawn with a stub and the name of its net.

use std::cell::RefCell;
use std::collections::BTreeMap;

use serde::Serialize;

use crate::circuit::{Circuit, Component, Net, natural_order};
use crate::symbol::{self, Symbol, n, rotated};

/// The room one unplaced component gets, in grid steps.
const CELL: [i32; 2] = [12, 13];

/// How the pieces are styled. The colours are custom properties with dark
/// defaults, so a page can set them and a picture file needs nothing else.
pub const STYLE: &str = "\
.scene{color:var(--ink,#dde3e9);font-family:system-ui,sans-serif}\
.scene text{fill:currentColor;stroke:none;dominant-baseline:central}\
.scene .ref,.scene .val,.scene .net-name,.scene .port-name{\
font-family:ui-monospace,Menlo,Consolas,'DejaVu Sans Mono','Liberation Mono',monospace}\
.scene .sym,.scene .wire,.scene .stub{fill:none;stroke:currentColor;stroke-width:0.16;\
stroke-linecap:round;stroke-linejoin:round}\
.scene .sym .f,.scene .dot{fill:currentColor}\
.scene .hit{fill:transparent;stroke:none}\
.scene .ref{font-size:1.1px}\
.scene .val,.scene .net-name,.scene .port-name{font-size:0.95px;fill:var(--faint,#8b97a5)}\
.scene .net.supply{color:var(--supply,#e8a23d)}\
.scene .net.ground{color:var(--ground,#6fae9b)}\
.scene .net.supply .net-name,.scene .net.ground .net-name,.scene .probe .net-name{fill:currentColor}\
.scene .stage-frame{fill:none;stroke:var(--line,#303843);stroke-width:0.12;stroke-dasharray:0.6 0.5}\
.scene .stage-name{font-size:1.2px;fill:var(--faint,#8b97a5)}\
.scene .probe{color:var(--probe-0,#56b4e9)}\
.scene .probe.p1{color:var(--probe-1,#cc79a7)}\
.scene .probe.p2{color:var(--probe-2,#f0e442)}\
.scene .probe.p3{color:var(--probe-3,#009e73)}\
.scene .probe.p4{color:var(--probe-4,#d55e00)}\
.scene .probe.p5{color:var(--probe-5,#e69f00)}\
.scene .unknown{stroke-dasharray:0.4 0.3}";

/// One piece of the drawing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    /// `component:R1`, `net:vcc`, `stage:input`, `port:in`, `probe:out`.
    pub key: String,
    /// One `<g>` element.
    pub svg: String,
    /// `[left, top, right, bottom]` of what it draws, text aside.
    pub bounds: [f64; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Scene {
    /// Everything, with a margin: every piece and every text.
    pub bounds: [f64; 4],
    /// In drawing order: frames, then nets, components, ports and probes.
    pub items: Vec<Item>,
}

/// What kind of thing a shape of the drawing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    /// A component's, port's, ground's or rail's symbol.
    Symbol,
    /// A piece of text.
    Label,
    /// One straight piece of a wire.
    Wire,
    /// A stage's frame.
    Frame,
}

/// One thing the drawing has, as a box: for checking a drawing and for
/// laying one out. `owner` is the key of the piece it is part of, except
/// for what is drawn at a pin of a net, which belongs to the pin's owner.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub owner: String,
    pub kind: ShapeKind,
    /// `[left, top, right, bottom]`; for a wire, its two ends.
    pub bounds: [f64; 4],
    /// A label's text; a wire's net; for a mark, its net.
    pub note: String,
    /// Whether it is what a net draws at a pin no wire reaches, or at a
    /// flag: a ground symbol, a rail, the net's name.
    pub mark: bool,
}

/// A pin of a component or the pin of a port, where it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct PinAt {
    /// `component:R1` or `port:in`.
    pub owner: String,
    pub pin: String,
    pub net: String,
    pub at: [f64; 2],
    /// The way out of the symbol: a unit step.
    pub facing: [f64; 2],
    /// Whether a wire or a flag of its net reaches it.
    pub reached: bool,
}

/// The drawing as boxes and pins.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Geometry {
    pub shapes: Vec<Shape>,
    pub pins: Vec<PinAt>,
}

/// The size text of a class is drawn at, as in `STYLE`.
fn text_size(class: &str) -> f64 {
    match class {
        "ref" => symbol::REFERENCE_TEXT,
        "stage-name" => 1.2,
        _ => symbol::VALUE_TEXT,
    }
}

/// About where a piece of text is: no font is measured, so a letter is
/// taken to be six tenths as wide as it is tall.
pub fn text_box(class: &str, at: [f64; 2], anchor: &str, content: &str) -> [f64; 4] {
    let size = text_size(class);
    let width = content.chars().count() as f64 * size * 0.6;
    let left = match anchor {
        "end" => at[0] - width,
        "middle" => at[0] - width / 2.0,
        _ => at[0],
    };
    [left, at[1] - size / 2.0, left + width, at[1] + size / 2.0]
}

/// The room kept between a text and the edge of the drawing.
const TEXT_MARGIN: f64 = 1.0;

pub(crate) const NOTHING: [f64; 4] = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];

pub(crate) fn join(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

fn around(point: [f64; 2], by: f64) -> [f64; 4] {
    [point[0] - by, point[1] - by, point[0] + by, point[1] + by]
}

pub(crate) fn grown(bounds: [f64; 4], by: f64) -> [f64; 4] {
    [
        bounds[0] - by,
        bounds[1] - by,
        bounds[2] + by,
        bounds[3] + by,
    ]
}

/// A text without what no XML may hold or show: the control characters
/// but the end of a line, and the two code points that are no
/// characters. A drawing with one in it is not read at all, so none is
/// let into one.
pub(crate) fn showable(text: &str) -> String {
    text.chars()
        .filter(|c| *c == '\n' || !(c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}')))
        .collect()
}

/// Text made safe to stand in SVG.
pub(crate) fn esc(text: &str) -> String {
    showable(text)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn text(class: &str, at: [f64; 2], anchor: &str, content: &str) -> String {
    format!(
        "<text class=\"{class}\" x=\"{}\" y=\"{}\" text-anchor=\"{anchor}\">{}</text>",
        n(at[0]),
        n(at[1]),
        esc(content)
    )
}

/// Where a symbol is: its origin, rotation, and whether it is mirrored.
#[derive(Debug, Clone, Copy)]
struct Pose {
    at: [i32; 2],
    rot: u16,
    mirror: bool,
}

impl Pose {
    fn point(&self, point: [f64; 2]) -> [f64; 2] {
        let mirrored = if self.mirror {
            [-point[0], point[1]]
        } else {
            point
        };
        let [x, y] = rotated(mirrored, self.rot);
        [x + f64::from(self.at[0]), y + f64::from(self.at[1])]
    }

    fn bounds(&self, [l, t, r, b]: [f64; 4]) -> [f64; 4] {
        let [x1, y1] = self.point([l, t]);
        let [x2, y2] = self.point([r, b]);
        [x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)]
    }

    fn transform(&self) -> String {
        let mut transform = format!("translate({} {})", self.at[0], self.at[1]);
        if self.rot != 0 {
            transform.push_str(&format!(" rotate({})", -i32::from(self.rot)));
        }
        if self.mirror {
            transform.push_str(" scale(-1 1)");
        }
        transform
    }

    /// The symbol's outline, in place.
    fn outline(&self, symbol: &Symbol) -> String {
        let paths: String = symbol
            .outline
            .iter()
            .map(|stroke| {
                let class = if stroke.fill { " class=\"f\"" } else { "" };
                format!("<path{class} d=\"{}\"/>", stroke.d)
            })
            .collect();
        format!(
            "<g class=\"sym\" transform=\"{}\">{paths}</g>",
            self.transform()
        )
    }

    /// The reference and value labels, upright beside the symbol. A
    /// mirrored symbol turned one way looks like the plain one turned the
    /// other way and flipped, so its labels are those, flipped.
    fn labels(&self, symbol: &Symbol, reference: &str, value: &str) -> String {
        self.label_places(symbol, reference, value)
            .into_iter()
            .map(|(class, at, anchor, content)| text(class, at, anchor, content))
            .collect()
    }

    /// Where the labels go: class, point, anchor and text.
    fn label_places<'t>(
        &self,
        symbol: &Symbol,
        reference: &'t str,
        value: &'t str,
    ) -> Vec<(&'static str, [f64; 2], &'static str, &'t str)> {
        let rot = if self.mirror {
            (360 - self.rot) % 360
        } else {
            self.rot
        };
        let labels = symbol.labels[usize::from(rot / 90)];
        let place = |label: symbol::Label| {
            let (x, anchor) = match (self.mirror, label.anchor) {
                (false, anchor) => (label.x, anchor),
                (true, "start") => (-label.x, "end"),
                (true, "end") => (-label.x, "start"),
                (true, anchor) => (-label.x, anchor),
            };
            (
                [x + f64::from(self.at[0]), label.y + f64::from(self.at[1])],
                anchor,
            )
        };
        let mut out = Vec::new();
        for (class, label, content) in [
            ("ref", labels.reference, reference),
            ("val", labels.value, value),
        ] {
            if !content.is_empty() {
                let (at, anchor) = place(label);
                out.push((class, at, anchor, content));
            }
        }
        out
    }
}

/// About how wide a stage's name is drawn, with its margins.
fn name_width(name: &str) -> f64 {
    name.chars().count() as f64 * 0.7 + 1.6
}

/// Which way a pin points: away from the side of the symbol it is on.
/// A pin in a corner points along the side it is further out on.
fn facing(point: [f64; 2], [l, t, r, b]: [f64; 4]) -> [f64; 2] {
    let centre = [(l + r) / 2.0, (t + b) / 2.0];
    let out = [(point[0] - centre[0]).abs(), (point[1] - centre[1]).abs()];
    let sides = [
        (point[0] - l, out[0], [-1.0, 0.0]),
        (r - point[0], out[0], [1.0, 0.0]),
        (point[1] - t, out[1], [0.0, -1.0]),
        (b - point[1], out[1], [0.0, 1.0]),
    ];
    let mut best = sides[0];
    for side in sides {
        let nearer = side.0 < best.0 - 1e-9;
        let as_near = (side.0 - best.0).abs() <= 1e-9;
        if nearer || (as_near && side.1 > best.1 + 1e-9) {
            best = side;
        }
    }
    best.2
}

/// Draws a piece of text: class, point, anchor, content.
type DrawText<'a> = dyn Fn(&str, [f64; 2], &str, &str) -> String + 'a;

/// A pin of a net, where it is drawn and which way it points.
struct NetPin {
    /// `component:R1` or `port:in`.
    owner: String,
    pin: String,
    at: [f64; 2],
    facing: [f64; 2],
}

struct Builder<'a> {
    circuit: &'a Circuit,
    library: Vec<Symbol>,
    pins: BTreeMap<String, Vec<NetPin>>,
    items: Vec<Item>,
    geometry: RefCell<Geometry>,
}

impl<'a> Builder<'a> {
    fn symbol(&self, id: &str) -> &Symbol {
        self.library
            .iter()
            .find(|symbol| symbol.id == id)
            .expect("a symbol of the library")
    }

    /// The symbol a component is drawn with: its kind's, or the variant
    /// that has the optional pins it uses.
    fn symbol_of(&self, component: &Component) -> Option<&Symbol> {
        let id = symbol::drawn_as(&component.kind, |pin| component.pins.contains_key(pin));
        self.library
            .iter()
            .find(|symbol| {
                symbol.id == id && (symbol.id == component.kind || !symbol.kinds.contains(&id))
            })
            .or_else(|| {
                self.library
                    .iter()
                    .find(|symbol| symbol.kinds.contains(&component.kind.as_str()))
            })
    }

    fn shape(&self, owner: &str, kind: ShapeKind, bounds: [f64; 4], note: &str) {
        self.geometry.borrow_mut().shapes.push(Shape {
            owner: owner.to_owned(),
            kind,
            bounds,
            note: note.to_owned(),
            mark: false,
        });
    }

    /// A piece of text, drawn and noted.
    fn text(&self, owner: &str, class: &str, at: [f64; 2], anchor: &str, content: &str) -> String {
        self.shape(
            owner,
            ShapeKind::Label,
            text_box(class, at, anchor, content),
            content,
        );
        text(class, at, anchor, content)
    }

    fn class_of(&self, net: &str) -> &str {
        self.circuit
            .nets
            .iter()
            .find(|known| known.name == net)
            .map_or("signal", |known| known.class.as_str())
    }

    fn push(&mut self, key: String, class: &str, body: String, bounds: [f64; 4]) {
        let svg = format!("<g class=\"{class}\" data-key=\"{}\">{body}</g>", esc(&key));
        self.items.push(Item { key, svg, bounds });
    }

    /// Positions for everything: what the file says, and for what it does
    /// not place, a grid by stage, in the order of the stages.
    fn poses(&self) -> Vec<(&'a Component, Pose, bool)> {
        let circuit = self.circuit;
        let mut components: Vec<&'a Component> = circuit.components.iter().collect();
        components.sort_by(|a, b| natural_order(&a.reference, &b.reference));
        let placed_bounds = components
            .iter()
            .filter_map(|component| component.at)
            .fold(NOTHING, |all, at| {
                join(all, around([f64::from(at[0]), f64::from(at[1])], 4.0))
            });

        let stage_of = |component: &Component| {
            circuit
                .stages
                .iter()
                .position(|stage| Some(&stage.id) == component.stage.as_ref())
                .unwrap_or(circuit.stages.len())
        };
        let mut groups: Vec<Vec<&Component>> = vec![Vec::new(); circuit.stages.len() + 1];
        for component in components.iter().filter(|component| component.at.is_none()) {
            groups[stage_of(component)].push(component);
        }
        groups.retain(|group| !group.is_empty());

        // As many rows as make the whole about one and a half times as
        // wide as it is tall.
        let count: usize = groups.iter().map(Vec::len).sum();
        let width = |rows: usize| -> i32 {
            let columns: usize = groups.iter().map(|group| group.len().div_ceil(rows)).sum();
            columns as i32 * CELL[0] + (groups.len() as i32 - 1).max(0) * 6
        };
        let rows = (2..=count.max(2))
            .find(|rows| f64::from(width(*rows)) <= 1.5 * (*rows as f64) * f64::from(CELL[1]))
            .unwrap_or(count.max(1));
        let (left, top) = if placed_bounds == NOTHING {
            (0, 0)
        } else {
            (placed_bounds[0] as i32, placed_bounds[3] as i32 + 10)
        };

        let mut fallback: BTreeMap<&str, Pose> = BTreeMap::new();
        let mut x = left;
        for group in &groups {
            for (index, component) in group.iter().enumerate() {
                let column = (index / rows) as i32;
                let row = (index % rows) as i32;
                // Two-pin parts stand upright, first pin on top, so the
                // names of their nets have room beside them.
                let flat = self.symbol_of(component).is_some_and(|symbol| {
                    symbol.pins.len() == 2 && symbol.pins.iter().all(|pin| pin.y == 0)
                });
                fallback.insert(
                    &component.reference,
                    Pose {
                        at: [x + column * CELL[0] + 5, top + row * CELL[1] + 7],
                        rot: if flat { 270 } else { 0 },
                        mirror: false,
                    },
                );
            }
            // Room for the stage's name above a narrow group.
            let named = group[0]
                .stage
                .as_ref()
                .and_then(|id| circuit.stages.iter().find(|stage| stage.id == *id))
                .map_or(0, |stage| name_width(&stage.name).ceil() as i32);
            x += (group.len().div_ceil(rows) as i32 * CELL[0]).max(named) + 6;
        }

        components
            .into_iter()
            .map(|component| match component.at {
                Some(at) => {
                    let pose = Pose {
                        at,
                        rot: component.rot,
                        mirror: component.mirror,
                    };
                    (component, pose, true)
                }
                None => (component, fallback[component.reference.as_str()], false),
            })
            .collect()
    }

    fn components(&mut self) -> Vec<(String, [f64; 4])> {
        let mut drawn = Vec::new();
        for (component, pose, placed) in self.poses() {
            let value = [&component.value, &component.part, &component.model]
                .into_iter()
                .flatten()
                .next()
                .map_or("", String::as_str);
            let (body, bounds) = match self.symbol_of(component).cloned() {
                Some(symbol) => {
                    let bounds = pose.bounds(symbol.bounds);
                    for pin in &symbol.pins {
                        if let Some(Some(net)) = component.pins.get(pin.name) {
                            let at = pose.point([f64::from(pin.x), f64::from(pin.y)]);
                            self.pins.entry(net.clone()).or_default().push(NetPin {
                                owner: format!("component:{}", component.reference),
                                pin: pin.name.to_owned(),
                                at,
                                facing: facing(at, bounds),
                            });
                        }
                    }
                    let key = format!("component:{}", component.reference);
                    for (class, at, anchor, content) in
                        pose.label_places(&symbol, &component.reference, value)
                    {
                        self.shape(
                            &key,
                            ShapeKind::Label,
                            text_box(class, at, anchor, content),
                            content,
                        );
                    }
                    let body = format!(
                        "{}{}",
                        pose.outline(&symbol),
                        pose.labels(&symbol, &component.reference, value)
                    );
                    (body, bounds)
                }
                // A kind this build does not know: a box with its name.
                None => {
                    let at = [f64::from(pose.at[0]), f64::from(pose.at[1])];
                    let body = format!(
                        "<rect class=\"sym unknown\" x=\"{}\" y=\"{}\" width=\"4\" height=\"2\"/>{}",
                        n(at[0] - 2.0),
                        n(at[1] - 1.0),
                        text("ref", at, "middle", &component.reference)
                    );
                    (body, [at[0] - 2.0, at[1] - 1.0, at[0] + 2.0, at[1] + 1.0])
                }
            };
            self.shape(
                &format!("component:{}", component.reference),
                ShapeKind::Symbol,
                bounds,
                "",
            );
            let [l, t, r, b] = grown(bounds, 0.3);
            let hit = format!(
                "<rect class=\"hit\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
                n(l),
                n(t),
                n(r - l),
                n(b - t)
            );
            let class = if placed {
                "component"
            } else {
                "component unplaced"
            };
            self.push(
                format!("component:{}", component.reference),
                class,
                hit + &body,
                bounds,
            );
            if let Some(stage) = &component.stage {
                drawn.push((stage.clone(), bounds));
            }
        }
        drawn
    }

    /// A light frame around each stage's components, with its name.
    fn stages(&self, drawn: &[(String, [f64; 4])]) -> Vec<Item> {
        let mut frames = Vec::new();
        for stage in &self.circuit.stages {
            let inside = drawn
                .iter()
                .filter(|(id, _)| *id == stage.id)
                .fold(NOTHING, |all, (_, bounds)| join(all, *bounds));
            if inside == NOTHING {
                continue;
            }
            // The name is above what a component draws over itself: a rail and
            // its net's name reach three and a half steps up.
            let [l, t, b] = [inside[0] - 2.5, inside[1] - 6.0, inside[3] + 2.5];
            // At least as wide as its name.
            let r = (inside[2] + 2.5).max(l + name_width(&stage.name));
            let key = format!("stage:{}", stage.id);
            let svg = format!(
                "<g class=\"stage\" data-key=\"{}\"><rect class=\"stage-frame\" x=\"{}\" y=\"{}\" \
                 width=\"{}\" height=\"{}\" rx=\"0.6\"/>{}</g>",
                esc(&key),
                n(l),
                n(t),
                n(r - l),
                n(b - t),
                self.text(&key, "stage-name", [l + 0.8, t + 1.1], "start", &stage.name)
            );
            self.shape(&key, ShapeKind::Frame, [l, t, r, b], &stage.name);
            frames.push(Item {
                key,
                svg,
                bounds: [l, t, r, b],
            });
        }
        frames
    }

    /// Jacks, the speaker and the supplies, each with its pin on its net.
    fn ports(&mut self, around_all: [f64; 4]) {
        let circuit = self.circuit;
        let [left, top, right, _] = if around_all == NOTHING {
            [0.0; 4]
        } else {
            around_all
        };
        let mut waiting = [0, 0, 0];
        for port in &circuit.ports {
            let (symbol_id, pin_name, mirror, out) = match (port.kind.as_str(), &port.load) {
                ("supply", _) => ("rail", "1", false, [0.0, 1.0]),
                ("output", Some(load)) if load.kind == "speaker" => {
                    ("speaker", "+", false, [-1.0, 0.0])
                }
                ("output", _) => ("jack", "tip", true, [-1.0, 0.0]),
                _ => ("jack", "tip", false, [1.0, 0.0]),
            };
            // A port that is not placed waits beside the circuit: inputs on
            // the left, outputs on the right, supplies above.
            let at = port.at.unwrap_or_else(|| {
                let (slot, x, y) = match port.kind.as_str() {
                    "supply" => (2, left + 6.0, top - 8.0),
                    "output" => (1, right + 10.0, top + 6.0),
                    _ => (0, left - 10.0, top + 6.0),
                };
                let index = f64::from(waiting[slot]);
                waiting[slot] += 1;
                if slot == 2 {
                    [(x + index * 12.0) as i32, y as i32]
                } else {
                    [x as i32, (y + index * 8.0) as i32]
                }
            });
            let symbol = self.symbol(symbol_id).clone();
            let pin = symbol
                .pins
                .iter()
                .find(|pin| pin.name == pin_name)
                .expect("the port's pin");
            // The symbol is placed so that this pin is at the port's point.
            let mut pose = Pose {
                at: [0, 0],
                rot: port.rot,
                mirror,
            };
            let offset = pose.point([f64::from(pin.x), f64::from(pin.y)]);
            pose.at = [at[0] - offset[0] as i32, at[1] - offset[1] as i32];
            let point = [f64::from(at[0]), f64::from(at[1])];
            let facing = rotated(out, port.rot);
            let key = format!("port:{}", port.name);
            self.pins.entry(port.net.clone()).or_default().push(NetPin {
                owner: key.clone(),
                pin: pin_name.to_owned(),
                at: point,
                facing,
            });

            let bounds = pose.bounds(symbol.bounds);
            self.shape(&key, ShapeKind::Symbol, bounds, "");
            let mut body = pose.outline(&symbol);
            // The other pin of a jack or speaker is the ground.
            let ground = self.symbol("ground").clone();
            for other in symbol.pins.iter().filter(|other| other.name != pin_name) {
                let [x, y] = pose.point([f64::from(other.x), f64::from(other.y)]);
                let down = Pose {
                    at: [x as i32, y as i32],
                    rot: 0,
                    mirror: false,
                };
                self.shape(&key, ShapeKind::Symbol, down.bounds(ground.bounds), "");
                body.push_str(&down.outline(&ground));
            }
            let label = match (&port.voltage, port.kind.as_str()) {
                (Some(voltage), "supply") if !port.name.contains(voltage.as_str()) => {
                    format!("{} {voltage} V", port.name)
                }
                _ => port.name.clone(),
            };
            let label_at = if symbol_id == "rail" {
                let [x, y] = pose.point([0.0, -1.8]);
                [x, y]
            } else {
                [(bounds[0] + bounds[2]) / 2.0, bounds[1] - 0.9]
            };
            body.push_str(&self.text(&key, "port-name", label_at, "middle", &label));
            self.push(key, "port", body, bounds);
        }
    }

    fn nets(&mut self) {
        let circuit = self.circuit;
        let mut names = circuit.used_nets();
        for net in &circuit.nets {
            if !names.contains(&net.name) {
                names.push(net.name.clone());
            }
        }
        names.sort_by(|a, b| natural_order(a, b));
        let empty = Net {
            name: String::new(),
            class: "signal".to_owned(),
            wires: Vec::new(),
            flags: Vec::new(),
        };
        for name in names {
            let net = circuit
                .nets
                .iter()
                .find(|net| net.name == name)
                .unwrap_or(&empty);
            let class = self.class_of(&name).to_owned();
            let pins = self.pins.remove(&name).unwrap_or_default();
            let (body, bounds) = self.net(&name, &class, net, &pins);
            if !body.is_empty() {
                self.push(
                    format!("net:{name}"),
                    &format!("net {}", esc(&class)),
                    body,
                    bounds,
                );
            }
        }
    }

    /// A ground symbol, a rail with the net's name, or just the name, at a
    /// point, facing a way.
    /// `owner` is whose it is in the drawing's geometry: the net's for a
    /// flag, the pin's owner for what is drawn at a pin.
    fn mark(&self, owner: &str, name: &str, class: &str, at: [f64; 2], facing: [f64; 2]) -> String {
        let place = |rot: u16| Pose {
            at: [at[0] as i32, at[1] as i32],
            rot,
            mirror: false,
        };
        let text = |class: &str, at: [f64; 2], anchor: &str, content: &str| {
            self.text(owner, class, at, anchor, content)
        };
        let symbol = |id: &str, rot: u16| {
            let symbol = self.symbol(id);
            self.shape(
                owner,
                ShapeKind::Symbol,
                place(rot).bounds(symbol.bounds),
                name,
            );
            place(rot).outline(symbol)
        };
        let before = self.geometry.borrow().shapes.len();
        let drawn = Self::mark_drawn(name, class, at, facing, &text, &symbol);
        for shape in &mut self.geometry.borrow_mut().shapes[before..] {
            shape.mark = true;
            shape.note = name.to_owned();
        }
        drawn
    }

    fn mark_drawn(
        name: &str,
        class: &str,
        at: [f64; 2],
        facing: [f64; 2],
        text: &DrawText<'_>,
        symbol: &dyn Fn(&str, u16) -> String,
    ) -> String {
        match class {
            // A ground points down unless the pin points up.
            "ground" => symbol("ground", if facing[1] < 0.0 { 180 } else { 0 }),
            // A rail points up unless the pin points down. At a pin that
            // points sideways there is no room for one between the pins
            // above and below: there the supply is named, like any net.
            "supply" if facing[0] == 0.0 => {
                let down = facing[1] > 0.0;
                let label = [at[0], at[1] + if down { 1.8 } else { -1.8 }];
                format!(
                    "{}{}",
                    symbol("rail", if down { 180 } else { 0 }),
                    text("net-name", label, "middle", name)
                )
            }
            _ => {
                let (label, anchor) = match facing {
                    [x, _] if x > 0.0 => ([at[0] + 0.35, at[1]], "start"),
                    [x, _] if x < 0.0 => ([at[0] - 0.35, at[1]], "end"),
                    [_, y] if y < 0.0 => ([at[0], at[1] - 0.7], "middle"),
                    _ => ([at[0], at[1] + 0.7], "middle"),
                };
                text("net-name", label, anchor, name)
            }
        }
    }

    fn net(&self, name: &str, class: &str, net: &Net, pins: &[NetPin]) -> (String, [f64; 4]) {
        let mut body = String::new();
        let mut bounds = NOTHING;
        let point = |x: i32, y: i32| [f64::from(x), f64::from(y)];
        let same =
            |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
        // Whether `p` is on the wire from `a` to `b`, and if so whether at
        // an end of it.
        let on = |p: [f64; 2], a: [f64; 2], b: [f64; 2]| -> Option<bool> {
            if same(p, a) || same(p, b) {
                return Some(true);
            }
            let cross = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            let within = p[0] >= a[0].min(b[0])
                && p[0] <= a[0].max(b[0])
                && p[1] >= a[1].min(b[1])
                && p[1] <= a[1].max(b[1]);
            (cross.abs() < 1e-6 && within).then_some(false)
        };
        let wires: Vec<([f64; 2], [f64; 2])> = net
            .wires
            .iter()
            .map(|[x1, y1, x2, y2]| (point(*x1, *y1), point(*x2, *y2)))
            .collect();

        if !wires.is_empty() {
            let d: String = wires
                .iter()
                .map(|(a, b)| format!("M{} {}L{} {}", n(a[0]), n(a[1]), n(b[0]), n(b[1])))
                .collect();
            body.push_str(&format!("<path class=\"wire\" d=\"{d}\"/>"));
            for (a, b) in &wires {
                bounds = join(join(bounds, around(*a, 0.0)), around(*b, 0.0));
                self.shape(
                    &format!("net:{name}"),
                    ShapeKind::Wire,
                    [a[0], a[1], b[0], b[1]],
                    name,
                );
            }
        }

        // A dot wherever three or more things of the net meet.
        let mut ends: Vec<[f64; 2]> = wires.iter().flat_map(|(a, b)| [*a, *b]).collect();
        ends.sort_by(|a, b| a.partial_cmp(b).expect("grid points"));
        ends.dedup_by(|a, b| same(*a, *b));
        for end in ends {
            let from_wires: usize = wires
                .iter()
                .filter_map(|(a, b)| on(end, *a, *b))
                .map(|at_end| if at_end { 1 } else { 2 })
                .sum();
            let from_pins = pins.iter().filter(|pin| same(pin.at, end)).count();
            if from_wires + from_pins >= 3 {
                body.push_str(&format!(
                    "<circle class=\"dot\" cx=\"{}\" cy=\"{}\" r=\"0.24\"/>",
                    n(end[0]),
                    n(end[1])
                ));
            }
        }

        for flag in &net.flags {
            let at = point(flag.at[0], flag.at[1]);
            body.push_str(&self.mark(
                &format!("net:{name}"),
                name,
                class,
                at,
                rotated([0.0, if class == "ground" { 1.0 } else { -1.0 }], flag.rot),
            ));
            bounds = join(bounds, around(at, 1.8));
        }

        // A pin that nothing reaches says which net it is on.
        for (index, pin) in pins.iter().enumerate() {
            let wired = wires.iter().any(|(a, b)| on(pin.at, *a, *b).is_some());
            let flagged = net
                .flags
                .iter()
                .any(|flag| same(point(flag.at[0], flag.at[1]), pin.at));
            let met = pins
                .iter()
                .enumerate()
                .any(|(other, pin2)| other != index && same(pin2.at, pin.at));
            self.geometry.borrow_mut().pins.push(PinAt {
                owner: pin.owner.clone(),
                pin: pin.pin.clone(),
                net: name.to_owned(),
                at: pin.at,
                facing: pin.facing,
                reached: wired || flagged || met,
            });
            if wired || flagged || met {
                continue;
            }
            let end = [pin.at[0] + pin.facing[0], pin.at[1] + pin.facing[1]];
            body.push_str(&format!(
                "<path class=\"stub\" d=\"M{} {}L{} {}\"/>",
                n(pin.at[0]),
                n(pin.at[1]),
                n(end[0]),
                n(end[1])
            ));
            body.push_str(&self.mark(&pin.owner, name, class, end, pin.facing));
            bounds = join(bounds, around(end, 1.8));
        }
        (body, bounds)
    }

    fn probes(&mut self) {
        let circuit = self.circuit;
        let symbol = self.symbol("probe").clone();
        // A probe's colour is its place among the circuit's probes, placed
        // or not: the same one the analysis pane draws its trace in.
        for (order, probe) in circuit.probes.iter().enumerate() {
            // A probe that is not placed is in the file but not the picture.
            let Some(at) = probe.at else { continue };
            let pose = Pose {
                at,
                rot: 0,
                mirror: false,
            };
            let label = pose.point([2.1, -1.22]);
            let key = format!("probe:{}", probe.name);
            let body = format!(
                "{}{}",
                pose.outline(&symbol),
                self.text(&key, "net-name", label, "start", &probe.name)
            );
            self.push(
                format!("probe:{}", probe.name),
                &format!("probe p{}", order % PROBE_COLOURS),
                body,
                pose.bounds(symbol.bounds),
            );
        }
    }
}

impl Scene {
    /// The drawing of a circuit. Any circuit that can be read can be
    /// drawn, valid or not.
    pub fn of(circuit: &Circuit) -> Self {
        Self::with_geometry(circuit).0
    }

    /// The drawing, and the same as boxes and pins.
    pub fn with_geometry(circuit: &Circuit) -> (Self, Geometry) {
        // What a file holds that cannot be drawn as it is (a rotation
        // that is none, a place off the sheet) is drawn as near to it as
        // can be: nothing below meets either.
        let circuit = &*circuit.drawable();
        let mut builder = Builder {
            circuit,
            library: symbol::library(),
            pins: BTreeMap::new(),
            items: Vec::new(),
            geometry: RefCell::new(Geometry::default()),
        };
        let drawn = builder.components();
        let components = std::mem::take(&mut builder.items);
        let all = components
            .iter()
            .fold(NOTHING, |all, item| join(all, item.bounds));
        builder.ports(all);
        let ports = std::mem::take(&mut builder.items);
        builder.nets();
        let nets = std::mem::take(&mut builder.items);
        builder.probes();
        let probes = std::mem::take(&mut builder.items);

        // The single sheet has no frames: its stages are joined.
        let mut items = match circuit.shows() {
            crate::circuit::Arrangement::Staged => builder.stages(&drawn),
            crate::circuit::Arrangement::Single => Vec::new(),
        };
        items.extend(nets);
        items.extend(components);
        items.extend(ports);
        items.extend(probes);
        let bounds = items
            .iter()
            .fold(NOTHING, |all, item| join(all, item.bounds));
        let geometry = builder.geometry.into_inner();
        let bounds = if bounds == NOTHING {
            [-10.0, -10.0, 10.0, 10.0]
        } else {
            // Every text is inside too, however long it is: a net's name
            // at a pin on the edge, a port's above its jack.
            geometry
                .shapes
                .iter()
                .filter(|shape| shape.kind == ShapeKind::Label)
                .fold(grown(bounds, 3.0), |all, shape| {
                    join(all, grown(shape.bounds, TEXT_MARGIN))
                })
        };
        (Self { bounds, items }, geometry)
    }

    /// The item with this key.
    pub fn item(&self, key: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.key == key)
    }

    /// The drawing as one SVG file, one item per line.
    pub fn to_svg(&self) -> String {
        let [l, t, r, b] = self.bounds;
        let mut out = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\">\n\
             <style>{STYLE}</style>\n\
             <rect x=\"{0}\" y=\"{1}\" width=\"{2}\" height=\"{3}\" fill=\"#11151a\"/>\n\
             <g class=\"scene\">\n",
            n(l),
            n(t),
            n(r - l),
            n(b - t),
            n((r - l) * 10.0),
            n((b - t) * 10.0)
        );
        for item in &self.items {
            out.push_str(&item.svg);
            out.push('\n');
        }
        out.push_str("</g>\n</svg>\n");
        out
    }
}

/// What makes a circuit's signal nets fainter when the scene is of the
/// class `classes`, so that its supplies and its ground stand out in
/// their colours.
pub const CLASSES_STYLE: &str = ".classes .net.signal{opacity:0.35}";

/// How what a run found is styled over the drawing. Apart from `STYLE`,
/// so that a picture file carries it only when results are asked for.
pub const OVERLAY_STYLE: &str = concat!(
    "\
.scene .reading path.reach{fill:none;stroke:transparent;stroke-width:0.9;stroke-linecap:round;\
pointer-events:stroke}\
.scene .reading rect.reach{fill:transparent;stroke:none}\
.scene .reading .volts{font-size:0.9px;fill:var(--mark,#5cc8ff);paint-order:stroke;\
font-family:ui-monospace,Menlo,Consolas,'DejaVu Sans Mono','Liberation Mono',monospace;\
stroke:var(--paper,#11151a);stroke-width:0.3px;stroke-linejoin:round}\
.scene .warning .sign{fill:var(--changed,#e0a458);stroke:none}\
.scene .warning .bang{font-size:0.8px;font-weight:700;fill:var(--paper,#11151a)}",
    crate::mark::heat_style!(
        "sch", thin "0.14", thick "0.28", hair "0.1", dashes "0.42 0.35", stale "0.2 0.28"
    )
);

/// What a run at rest found, as pieces to lay over the drawing of the
/// circuit as it is now: `reading:net:NAME` for the voltage of each net
/// that is drawn and was measured, and `warning:REF` for each warning.
///
/// A reading holds the voltage as text and, unseen, everything the net
/// draws, a little wider, so that a pointer on the net is on its reading.
/// The ground has none: it is where the others are measured from.
pub fn overlay(
    circuit: &Circuit,
    point: &crate::results::OperatingPoint,
    warnings: &[crate::results::Warning],
) -> Vec<Item> {
    let (_, geometry) = Scene::with_geometry(circuit);
    // Everything drawn, as boxes: a reading or a sign goes where none is,
    // when there is such a place.
    let mut taken: Vec<[f64; 4]> = geometry
        .shapes
        .iter()
        .filter(|shape| shape.kind != ShapeKind::Frame)
        .map(|shape| {
            let [x1, y1, x2, y2] = shape.bounds;
            grown([x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)], 0.12)
        })
        .collect();
    let free = |taken: &[[f64; 4]], [l, t, r, b]: [f64; 4]| {
        !taken
            .iter()
            .any(|[tl, tt, tr, tb]| l < *tr && r > *tl && t < *tb && b > *tt)
    };
    let mut items = Vec::new();
    for (name, volts) in &point.nets {
        let class = circuit
            .nets
            .iter()
            .find(|net| &net.name == name)
            .map_or("signal", |net| net.class.as_str());
        if class == "ground" {
            continue;
        }
        let own = format!("net:{name}");
        let mut wires: Vec<[f64; 4]> = geometry
            .shapes
            .iter()
            .filter(|shape| shape.kind == ShapeKind::Wire && shape.owner == own)
            .map(|shape| shape.bounds)
            .collect();
        let marks: Vec<[f64; 4]> = geometry
            .shapes
            .iter()
            .filter(|shape| shape.mark && &shape.note == name)
            .map(|shape| shape.bounds)
            .collect();
        let said = crate::results::eng(*volts, "V");
        let length = |[x1, y1, x2, y2]: [f64; 4]| (x2 - x1).abs() + (y2 - y1).abs();
        // Beside one of its wires, the longest first: above or below the
        // middle of a level one, right or left of an upright one. For a
        // net drawn only by name, beside a place its name stands.
        let mut by_length = wires.clone();
        by_length.sort_by(|a, b| length(*b).total_cmp(&length(*a)));
        let mut places: Vec<([f64; 2], &str)> = Vec::new();
        for [x1, y1, x2, y2] in by_length {
            for part in [0.5, 0.25, 0.75] {
                let on = [x1 + (x2 - x1) * part, y1 + (y2 - y1) * part];
                if (y2 - y1).abs() < 1e-6 {
                    places.push(([on[0], on[1] - 0.75], "middle"));
                    places.push(([on[0], on[1] + 0.75], "middle"));
                } else {
                    places.push(([on[0] + 0.4, on[1]], "start"));
                    places.push(([on[0] - 0.4, on[1]], "end"));
                }
            }
        }
        for [left, top, right, bottom] in &marks {
            places.push(([right + 0.4, (top + bottom) / 2.0], "start"));
            places.push(([left - 0.4, (top + bottom) / 2.0], "end"));
        }
        let Some((at, anchor)) = places
            .iter()
            .copied()
            .find(|(at, anchor)| free(&taken, text_box("net-name", *at, anchor, &said)))
            .or_else(|| places.first().copied())
        else {
            continue;
        };
        taken.push(grown(text_box("net-name", at, anchor, &said), 0.12));
        wires.sort_by(|a, b| a.partial_cmp(b).expect("grid points"));
        let mut body = String::new();
        let mut bounds = text_box("net-name", at, anchor, &said);
        if !wires.is_empty() {
            let d: String = wires
                .iter()
                .map(|[x1, y1, x2, y2]| format!("M{} {}L{} {}", n(*x1), n(*y1), n(*x2), n(*y2)))
                .collect();
            body.push_str(&format!("<path class=\"reach\" d=\"{d}\"/>"));
        }
        for [left, top, right, bottom] in &marks {
            body.push_str(&format!(
                "<rect class=\"reach\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
                n(*left),
                n(*top),
                n(right - left),
                n(bottom - top)
            ));
        }
        for wire in &wires {
            let [x1, y1, x2, y2] = *wire;
            bounds = join(bounds, [x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)]);
        }
        body.push_str(&text("volts", at, anchor, &said));
        let key = format!("reading:net:{name}");
        items.push(Item {
            svg: format!("<g class=\"reading\" data-key=\"{}\">{body}</g>", esc(&key)),
            key,
            bounds,
        });
    }
    let mut marked: Vec<&str> = Vec::new();
    for warning in warnings {
        let reference = warning.reference.as_str();
        let own = format!("component:{reference}");
        let Some([left, top, right, bottom]) = geometry
            .shapes
            .iter()
            .find(|shape| shape.kind == ShapeKind::Symbol && !shape.mark && shape.owner == own)
            .map(|shape| shape.bounds)
        else {
            continue;
        };
        // One sign for a component, saying everything about it.
        if marked.contains(&reference) {
            continue;
        }
        marked.push(reference);
        let said: Vec<&str> = warnings
            .iter()
            .filter(|other| other.reference == reference)
            .map(|other| other.message.as_str())
            .collect();
        // At a corner of the symbol: the first with nothing there.
        let corners = [
            (right + 0.9, top - 0.2),
            (left - 0.9, top - 0.2),
            (right + 0.9, bottom + 0.4),
            (left - 0.9, bottom + 0.4),
        ];
        let sign = |(x, y): (f64, f64)| [x - 0.75, y - 0.75, x + 0.75, y + 0.55];
        let (x, y) = corners
            .into_iter()
            .find(|corner| free(&taken, sign(*corner)))
            .unwrap_or(corners[0]);
        taken.push(sign((x, y)));
        let key = format!("warning:{reference}");
        items.push(Item {
            svg: format!(
                "<g class=\"warning\" data-key=\"{}\"><title>{}</title>\
                 <path class=\"sign\" d=\"M{} {}L{} {}L{} {}Z\"/>{}</g>",
                esc(&key),
                esc(&said.join("\n")),
                n(x),
                n(y - 0.75),
                n(x + 0.75),
                n(y + 0.55),
                n(x - 0.75),
                n(y + 0.55),
                text("bang", [x, y + 0.12], "middle", "!")
            ),
            key,
            bounds: [x - 0.75, y - 0.75, x + 0.75, y + 0.55],
        });
    }
    items
}

/// The size of the letters of a part's heat on the schematic.
const HEAT_TEXT: f64 = 0.8;

/// The heat of a circuit's parts as pieces to lay over its drawing:
/// `heat:REF` for each device that dissipates, the mark every drawing
/// gives it ([`crate::mark`]): an outline about each of its sections in
/// its step's colour, and a tag clear of the symbols and the texts with
/// its watts, the share of what it may take, and how warm it gets.
/// Everything said of it is its title. They are hidden until asked for.
pub fn heat(circuit: &Circuit, marks: &crate::mark::Marks) -> Vec<Item> {
    use crate::mark::{edge, tags};
    let (_, geometry) = Scene::with_geometry(circuit);
    let mut taken: Vec<[f64; 4]> = geometry
        .shapes
        .iter()
        .filter(|shape| shape.kind != ShapeKind::Frame)
        .map(|shape| {
            let [x1, y1, x2, y2] = shape.bounds;
            // A tag keeps half a step off everything.
            grown([x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)], 0.5)
        })
        .collect();
    let mut items = Vec::new();
    // What is near, over or without a rating is placed first: its tag
    // is the larger and matters the more, and has the nearest free place.
    let mut parts: Vec<&crate::mark::Mark> = marks.parts.iter().collect();
    parts.sort_by_key(|mark| mark.state == "fine");
    for mark in parts {
        // Every section of the device is outlined; the tag goes by the
        // first.
        let symbols: Vec<[f64; 4]> = geometry
            .shapes
            .iter()
            .filter(|shape| shape.kind == ShapeKind::Symbol && !shape.mark)
            .filter(|shape| {
                shape.owner.strip_prefix("component:").is_some_and(|own| {
                    crate::circuit::split_reference(own).map_or(own, |(device, _)| device)
                        == mark.reference
                })
            })
            .map(|shape| shape.bounds)
            .collect();
        let Some(&first) = symbols.first() else {
            continue;
        };
        // Clear of its own name and value too, which stand beside it.
        let own = format!("component:{}", mark.reference);
        let about = geometry
            .shapes
            .iter()
            .filter(|shape| shape.kind == ShapeKind::Label)
            .filter(|shape| {
                shape.owner == own
                    || crate::circuit::split_reference(&shape.owner[shape.owner.len().min(10)..])
                        .is_some_and(|(device, _)| {
                            shape.owner.starts_with("component:") && device == mark.reference
                        })
            })
            .fold(grown(first, 0.3), |about, shape| {
                let [x1, y1, x2, y2] = shape.bounds;
                // Only what stands beside this section of it.
                let near = x1.min(x2) < first[2] + 8.0
                    && x1.max(x2) > first[0] - 8.0
                    && y1.min(y2) < first[3] + 2.0
                    && y1.max(y2) > first[1] - 2.0;
                if near {
                    join(about, [x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)])
                } else {
                    about
                }
            });
        let (plate, mut bounds) = tags(mark, about, HEAT_TEXT, 0.4, &mut taken);
        let mut body = format!("<title>{}</title>", esc(&mark.text));
        for symbol in &symbols {
            let frame = grown(*symbol, 0.3);
            body.push_str(&edge(mark, frame, 0.3));
            bounds = join(bounds, grown(frame, 0.3));
        }
        body.push_str(&plate);
        let key = format!("heat:{}", mark.reference);
        items.push(Item {
            svg: format!(
                "<g class=\"{}\" data-key=\"{}\">{body}</g>",
                mark.classes("sch", marks.stale),
                esc(&key)
            ),
            key,
            bounds,
        });
    }
    // In the marks' own order, whatever order they were placed in.
    items.sort_by_key(|item: &Item| {
        marks
            .parts
            .iter()
            .position(|mark| item.key.strip_prefix("heat:") == Some(mark.reference.as_str()))
            .unwrap_or(usize::MAX)
    });
    items
}

/// How many colours probes have before they come round again.
pub const PROBE_COLOURS: usize = 6;

/// The colours of a picture file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub paper: &'static str,
    pub ink: &'static str,
    pub faint: &'static str,
    pub line: &'static str,
    pub mark: &'static str,
    /// Nets that are a supply, and the ground.
    pub supply: &'static str,
    pub ground: &'static str,
    /// The first probe's, the second's: the colours of their traces.
    pub probes: [&'static str; PROBE_COLOURS],
    /// A board's copper, a colour for each layer: the front, the four
    /// there can be inside, the back.
    pub copper: [&'static str; COPPER_COLOURS],
    /// A pad, which is copper on every layer it has a hole through.
    pub pad: &'static str,
}

/// How many colours a board's copper has: one for each layer of the
/// largest board.
pub const COPPER_COLOURS: usize = 6;

/// The names the copper colours have in a stylesheet, in the palette's
/// order: `--copper-front`.
pub const COPPER_NAMES: [&str; COPPER_COLOURS] =
    ["front", "inner1", "inner2", "inner3", "inner4", "back"];

/// The canvas's own colours: the ones `web/style.css` sets. The probes'
/// are the Okabe-Ito set, which keeps apart for the common colour-vision
/// deficiencies.
pub const DARK: Palette = Palette {
    paper: "#11151a",
    ink: "#dde3e9",
    faint: "#8b97a5",
    line: "#303843",
    mark: "#5cc8ff",
    supply: "#e8a23d",
    ground: "#6fae9b",
    probes: [
        "#56b4e9", "#cc79a7", "#f0e442", "#009e73", "#d55e00", "#e69f00",
    ],
    copper: [
        "#d9634c", "#5fb36a", "#b07fd9", "#d9b84c", "#4cc4c4", "#4c8fd9",
    ],
    pad: "#c9b26a",
};

/// Dark on white, for paper.
pub const PAPER: Palette = Palette {
    paper: "#ffffff",
    ink: "#16181b",
    faint: "#5b6570",
    line: "#aab2bc",
    mark: "#1f6fd0",
    supply: "#9a5600",
    ground: "#2c6b5b",
    probes: [
        "#0072b2", "#a8508a", "#7d6f00", "#00785a", "#b84f00", "#8f6100",
    ],
    copper: [
        "#b23a22", "#2e7d3a", "#7a45a8", "#8a6d00", "#0f7f7f", "#1f5fae",
    ],
    pad: "#8c7a3a",
};

/// What a sheet says about itself in its corner: a title, then lines of
/// a word and what it is (`project`, `pedals/booster`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TitleBlock {
    pub title: String,
    pub lines: Vec<(String, String)>,
}

/// How a circuit is put on a sheet.
#[derive(Debug, Clone, Copy)]
pub struct Sheet<'a> {
    /// A stage's id or name: only that stage is in view.
    pub stage: Option<&'a str>,
    pub palette: Palette,
    pub title: Option<&'a TitleBlock>,
}

/// A circuit as a file: the canvas's drawing with its colours written
/// out, so that anything that reads SVG can show it.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub svg: String,
    /// Width and height in grid steps.
    pub size: [f64; 2],
}

/// A style with every custom property replaced by a colour.
pub(crate) fn style_in(style: &str, palette: &Palette) -> String {
    let mut out = String::new();
    let mut rest = style;
    while let Some(start) = rest.find("var(--") {
        out.push_str(&rest[..start]);
        let end = start + rest[start..].find(')').unwrap_or(rest.len() - start - 1);
        let name = rest[start + 6..end].split(',').next().unwrap_or_default();
        out.push_str(match name {
            "ink" => palette.ink,
            "faint" => palette.faint,
            "line" => palette.line,
            "mark" => palette.mark,
            "supply" => palette.supply,
            "ground" => palette.ground,
            "paper" | "well" => palette.paper,
            "pad" => palette.pad,
            // A state's colour is the same on every sheet: the one the
            // stylesheet falls back to.
            "ok" | "changed" | "bad" => rest[start + 6..end]
                .split_once(',')
                .map_or(palette.ink, |(_, colour)| colour),
            // A step of the heat's scale: the stylesheet's on the
            // display, a darker one on a white sheet.
            name if name.starts_with("heat-") => name[5..]
                .parse::<usize>()
                .ok()
                .and_then(|order| {
                    if palette.paper == PAPER.paper {
                        crate::mark::ON_PAPER.get(order)
                    } else {
                        crate::mark::COLOURS.get(order)
                    }
                })
                .copied()
                .unwrap_or(palette.ink),
            name if name.starts_with("copper-") => COPPER_NAMES
                .iter()
                .position(|layer| name[7..] == **layer)
                .map_or(palette.ink, |order| palette.copper[order]),
            name => name
                .strip_prefix("probe-")
                .and_then(|order| order.parse::<usize>().ok())
                .and_then(|order| palette.probes.get(order).copied())
                .unwrap_or(palette.ink),
        });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    // What only catches the pointer on the canvas is not part of a file.
    out.replace("fill:transparent", "fill:none")
}

/// The picture of a circuit: all of it or one stage, with a title block
/// if one is given. The pieces are the canvas's, text for text.
pub fn picture(circuit: &Circuit, sheet: &Sheet<'_>) -> Result<Picture, String> {
    picture_with(circuit, sheet, &Over::default())
}

/// What is laid over a circuit's picture when it is asked for.
#[derive(Debug, Clone, Copy, Default)]
pub struct Over<'a> {
    /// Pieces [`overlay`] and [`heat`] give.
    pub items: &'a [Item],
    /// Every net's voltage written out, and not only where a pointer is.
    pub voltages: bool,
    /// The heat of the parts.
    pub heat: bool,
    /// How the heat is marked: with it, the picture has the marks'
    /// legend under it.
    pub marks: Option<&'a crate::mark::Marks>,
    /// Signal nets fainter than supplies and the ground.
    pub classes: bool,
}

/// The same with what a run found laid over it. A picture shows results
/// only when they are asked for.
pub fn picture_with(
    circuit: &Circuit,
    sheet: &Sheet<'_>,
    over: &Over<'_>,
) -> Result<Picture, String> {
    let scene = Scene::of(circuit);
    let mut only = None;
    let view = match sheet.stage {
        None => scene.bounds,
        Some(wanted) => {
            let stage = circuit
                .stages
                .iter()
                .find(|stage| stage.id == wanted || stage.name.eq_ignore_ascii_case(wanted))
                .ok_or_else(|| format!("there is no stage `{wanted}`"))?;
            let frame = scene
                .item(&format!("stage:{}", stage.id))
                .ok_or_else(|| format!("the stage `{}` has nothing in it", stage.id))?;
            only = Some(stage.id.as_str());
            grown(frame.bounds, 2.0)
        }
    };
    // Of one stage: its own frame and components. Nets, ports and probes
    // stay, cut at the edge, since they say where the stage leads.
    let shown = |item: &Item| {
        let Some(only) = only else { return true };
        if let Some(id) = item.key.strip_prefix("stage:") {
            return id == only;
        }
        item.key.strip_prefix("component:").is_none_or(|reference| {
            circuit
                .components
                .iter()
                .any(|c| c.reference == reference && c.stage.as_deref() == Some(only))
        })
    };
    let mut style = STYLE.to_owned();
    if !over.items.is_empty() {
        style.push_str(OVERLAY_STYLE);
        // What the pane shows when its buttons are pressed.
        style.push_str(if over.voltages {
            ".scene .reading .volts{display:inline}"
        } else {
            ".scene .reading .volts{display:none}"
        });
        if over.heat {
            style.push_str(".heat.sch{display:inline}");
        }
    }
    if over.classes {
        style.push_str(&CLASSES_STYLE.replace(".classes ", ".scene "));
    }
    let style = style_in(&style, &sheet.palette);
    // Of the pieces laid over it: a part's only where the part is shown.
    let laid = |item: &&Item| {
        let Some(only) = only else { return true };
        ["warning:", "heat:"]
            .iter()
            .find_map(|prefix| item.key.strip_prefix(prefix))
            .is_none_or(|reference| {
                circuit
                    .components
                    .iter()
                    .any(|c| c.reference == reference && c.stage.as_deref() == Some(only))
            })
    };
    // With the heat, room for its marks and their legend.
    let over_items: Vec<&Item> = over.items.iter().filter(laid).collect();
    let (view, legend) = match over.marks.filter(|_| over.heat) {
        Some(marks) => {
            let (view, legend) = crate::mark::in_view(marks, "sch", view, &over_items, 0.9);
            (view, Some(legend))
        }
        None => (view, None),
    };
    let pieces = scene
        .items
        .iter()
        .filter(|item| shown(item))
        .chain(over_items)
        .chain(legend.as_ref())
        .map(|item| item.svg.as_str());
    Ok(on_sheet(view, &style, &sheet.palette, sheet.title, pieces))
}

/// Pieces of a drawing on a sheet: a ground of the palette's paper, the
/// style with its colours written out, and a title block under the
/// drawing if one is given.
pub(crate) fn on_sheet<'a>(
    view: [f64; 4],
    style: &str,
    palette: &Palette,
    title: Option<&TitleBlock>,
    pieces: impl Iterator<Item = &'a str>,
) -> Picture {
    let [l, t, mut r, mut b] = view;
    let mut corner = String::new();
    if let Some(block) = title {
        // The block sits under the drawing, at the right, inside a frame
        // around the whole sheet.
        let column = block
            .lines
            .iter()
            .map(|(word, _)| word.chars().count())
            .max()
            .unwrap_or(0) as f64
            * 0.6
            + 1.2;
        let wide = block
            .lines
            .iter()
            .map(|(_, value)| column + value.chars().count() as f64 * 0.6)
            .fold(block.title.chars().count() as f64 * 1.4 * 0.6, f64::max)
            + 2.0;
        let tall = 2.6 + block.lines.len() as f64 * 1.5;
        r = r.max(l + wide + 2.0);
        b += tall + 1.0;
        let [x, y] = [r - 1.0 - wide, b - 1.0 - tall];
        corner.push_str(&format!(
            "<g class=\"sheet\">\n<rect class=\"edge\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>\n\
             <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>\n\
             <text class=\"title\" x=\"{}\" y=\"{}\">{}</text>\n",
            n(l + 0.4),
            n(t + 0.4),
            n(r - l - 0.8),
            n(b - t - 0.8),
            n(x),
            n(y),
            n(wide),
            n(tall),
            n(x + 1.0),
            n(y + 1.4),
            esc(&block.title)
        ));
        for (row, (word, value)) in block.lines.iter().enumerate() {
            let line = y + 3.1 + row as f64 * 1.5;
            corner.push_str(&format!(
                "<text class=\"word\" x=\"{}\" y=\"{}\">{}</text>\
                 <text x=\"{}\" y=\"{}\">{}</text>\n",
                n(x + 1.0),
                n(line),
                esc(word),
                n(x + 1.0 + column),
                n(line),
                esc(value)
            ));
        }
        corner.push_str("</g>\n");
    }
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\">\n\
         <style>{}\
         .sheet{{color:{};font-family:system-ui,sans-serif;font-size:0.95px}}\
         .sheet rect{{fill:{};stroke:{};stroke-width:0.12}}\
         .sheet .edge{{fill:none}}\
         .sheet text{{fill:currentColor;dominant-baseline:central}}\
         .sheet .title{{font-size:1.4px}}.sheet .word{{fill:{}}}</style>\n\
         <rect x=\"{0}\" y=\"{1}\" width=\"{2}\" height=\"{3}\" fill=\"{}\"/>\n\
         <g class=\"scene\">\n",
        n(l),
        n(t),
        n(r - l),
        n(b - t),
        n((r - l) * 10.0),
        n((b - t) * 10.0),
        style,
        palette.ink,
        palette.paper,
        palette.line,
        palette.faint,
        palette.paper,
    );
    for piece in pieces {
        svg.push_str(piece);
        svg.push('\n');
    }
    svg.push_str("</g>\n");
    svg.push_str(&corner);
    svg.push_str("</svg>\n");
    Picture {
        svg,
        size: [r - l, b - t],
    }
}
