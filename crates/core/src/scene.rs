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

use std::collections::BTreeMap;

use serde::Serialize;

use crate::circuit::{Circuit, Component, Net, natural_order};
use crate::symbol::{self, Symbol, n, rotated};

/// The room one unplaced component gets, in grid steps.
const CELL: [i32; 2] = [12, 13];

/// How the pieces are styled. The colours are custom properties with dark
/// defaults, so a page can set them and a picture file needs nothing else.
pub const STYLE: &str = "\
.scene{color:var(--ink,#e4e7eb);font-family:system-ui,sans-serif}\
.scene text{fill:currentColor;stroke:none;dominant-baseline:central}\
.scene .sym,.scene .wire,.scene .stub{fill:none;stroke:currentColor;stroke-width:0.16;\
stroke-linecap:round;stroke-linejoin:round}\
.scene .sym .f,.scene .dot{fill:currentColor}\
.scene .hit{fill:transparent;stroke:none}\
.scene .ref{font-size:1.1px}\
.scene .val,.scene .net-name,.scene .port-name{font-size:0.95px;fill:var(--faint,#8d96a1)}\
.scene .net.supply,.scene .net.ground{color:var(--faint,#8d96a1)}\
.scene .stage-frame{fill:none;stroke:var(--line,#2b3036);stroke-width:0.12;stroke-dasharray:0.6 0.5}\
.scene .stage-name{font-size:1.2px;fill:var(--faint,#8d96a1)}\
.scene .probe{color:var(--mark,#6cb1ff)}\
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
    /// Everything, with a margin.
    pub bounds: [f64; 4],
    /// In drawing order: frames, then nets, components, ports and probes.
    pub items: Vec<Item>,
}

const NOTHING: [f64; 4] = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];

fn join(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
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

fn grown(bounds: [f64; 4], by: f64) -> [f64; 4] {
    [
        bounds[0] - by,
        bounds[1] - by,
        bounds[2] + by,
        bounds[3] + by,
    ]
}

/// Text made safe to stand in SVG.
fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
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
        let mut out = String::new();
        for (class, label, content) in [
            ("ref", labels.reference, reference),
            ("val", labels.value, value),
        ] {
            if !content.is_empty() {
                let (at, anchor) = place(label);
                out.push_str(&text(class, at, anchor, content));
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
fn facing(point: [f64; 2], [l, t, r, b]: [f64; 4]) -> [f64; 2] {
    let sides = [
        (point[0] - l, [-1.0, 0.0]),
        (r - point[0], [1.0, 0.0]),
        (point[1] - t, [0.0, -1.0]),
        (b - point[1], [0.0, 1.0]),
    ];
    let mut best = sides[0];
    for side in sides {
        if side.0 < best.0 - 1e-9 {
            best = side;
        }
    }
    best.1
}

/// A pin of a net, where it is drawn and which way it points.
struct NetPin {
    at: [f64; 2],
    facing: [f64; 2],
}

struct Builder<'a> {
    circuit: &'a Circuit,
    library: Vec<Symbol>,
    pins: BTreeMap<String, Vec<NetPin>>,
    items: Vec<Item>,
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
        let has = |pin: &str| component.pins.contains_key(pin);
        let id = match component.kind.as_str() {
            "transformer" if has("pct") => "transformer_output",
            "transformer" if has("sct") => "transformer_power",
            "triode" if has("h1") => "triode_heater",
            "pentode" if has("g3") => "pentode_g3",
            "pentode" if has("h1") => "pentode_heater",
            "rectifier_tube" if has("h1") => "rectifier_tube_heater",
            kind => kind,
        };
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
                                at,
                                facing: facing(at, bounds),
                            });
                        }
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
            let [l, t, b] = [inside[0] - 2.5, inside[1] - 4.0, inside[3] + 2.5];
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
                text("stage-name", [l + 0.8, t + 1.1], "start", &stage.name)
            );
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
            self.pins
                .entry(port.net.clone())
                .or_default()
                .push(NetPin { at: point, facing });

            let bounds = pose.bounds(symbol.bounds);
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
            body.push_str(&text("port-name", label_at, "middle", &label));
            self.push(format!("port:{}", port.name), "port", body, bounds);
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
    fn mark(&self, name: &str, class: &str, at: [f64; 2], facing: [f64; 2]) -> String {
        let place = |rot: u16| Pose {
            at: [at[0] as i32, at[1] as i32],
            rot,
            mirror: false,
        };
        match class {
            // A ground points down unless the pin points up.
            "ground" => place(if facing[1] < 0.0 { 180 } else { 0 }).outline(self.symbol("ground")),
            // A rail points up unless the pin points down.
            "supply" => {
                let down = facing[1] > 0.0;
                let label = [at[0], at[1] + if down { 1.8 } else { -1.8 }];
                format!(
                    "{}{}",
                    place(if down { 180 } else { 0 }).outline(self.symbol("rail")),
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
            body.push_str(&self.mark(name, class, end, pin.facing));
            bounds = join(bounds, around(end, 1.8));
        }
        (body, bounds)
    }

    fn probes(&mut self) {
        let circuit = self.circuit;
        let symbol = self.symbol("probe").clone();
        for probe in &circuit.probes {
            // A probe that is not placed is in the file but not the picture.
            let Some(at) = probe.at else { continue };
            let pose = Pose {
                at,
                rot: 0,
                mirror: false,
            };
            let label = pose.point([2.1, -1.22]);
            let body = format!(
                "{}{}",
                pose.outline(&symbol),
                text("net-name", label, "start", &probe.name)
            );
            self.push(
                format!("probe:{}", probe.name),
                "probe",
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
        let mut builder = Builder {
            circuit,
            library: symbol::library(),
            pins: BTreeMap::new(),
            items: Vec::new(),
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

        let mut items = builder.stages(&drawn);
        items.extend(nets);
        items.extend(components);
        items.extend(ports);
        items.extend(probes);
        let bounds = items
            .iter()
            .fold(NOTHING, |all, item| join(all, item.bounds));
        let bounds = if bounds == NOTHING {
            [-10.0, -10.0, 10.0, 10.0]
        } else {
            grown(bounds, 3.0)
        };
        Self { bounds, items }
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
             <rect x=\"{0}\" y=\"{1}\" width=\"{2}\" height=\"{3}\" fill=\"#16181b\"/>\n\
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
