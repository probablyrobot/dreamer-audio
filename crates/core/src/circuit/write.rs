//! Writing a circuit: always the same bytes for the same circuit.
//!
//! Keys come in a fixed order, values that say nothing (no part, no
//! rotation) are left out, and each component, net, control, port and
//! probe is one line. Components are ordered by reference and nets by
//! name, as a person would order them; stages, ports and probes keep the
//! order they were given, since for stages it is the signal's path.

use serde_json::Value;

use super::{
    Circuit, Component, Net, Places, Port, Probe, Setting, Termination, kind_named, natural_order,
};

/// A JSON string.
fn quoted(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

/// A control's setting: a rotation as its number, a position as a JSON
/// string like every other text. (What a setting prints as is for a
/// sentence, where a position stands between plain quotes.)
fn setting(setting: &Setting) -> String {
    match setting {
        Setting::Rotation(turn) => turn.to_string(),
        Setting::Position(position) => quoted(position),
    }
}

/// One object on one line, from the fields that are there.
fn line(fields: Vec<Option<(&str, String)>>) -> String {
    let fields: Vec<String> = fields
        .into_iter()
        .flatten()
        .map(|(key, value)| format!("{}: {value}", quoted(key)))
        .collect();
    format!("{{{}}}", fields.join(", "))
}

fn text<'a>(key: &'a str, value: &str) -> Option<(&'a str, String)> {
    Some((key, quoted(value)))
}

fn optional<'a>(key: &'a str, value: Option<&String>) -> Option<(&'a str, String)> {
    value.map(|value| (key, quoted(value)))
}

fn point(at: [i32; 2]) -> String {
    format!("[{}, {}]", at[0], at[1])
}

fn rotation(rot: u16) -> Option<(&'static str, String)> {
    (rot != 0).then(|| ("rot", rot.to_string()))
}

fn component(component: &Component) -> String {
    // Pins in the order the kind has them; any others after, by name.
    let known = kind_named(&component.kind);
    let mut pins: Vec<(&String, &Option<String>)> = component.pins.iter().collect();
    pins.sort_by_key(|(pin, _)| (known.map_or(usize::MAX, |kind| kind.pin_order(pin)), *pin));
    let pins: Vec<String> = pins
        .into_iter()
        .map(|(pin, net)| {
            let net = net.as_deref().map_or("null".to_owned(), quoted);
            format!("{}: {net}", quoted(pin))
        })
        .collect();
    line(vec![
        text("ref", &component.reference),
        text("kind", &component.kind),
        optional("value", component.value.as_ref()),
        optional("model", component.model.as_ref()),
        optional("part", component.part.as_ref()),
        Some(("pins", format!("{{{}}}", pins.join(", ")))),
        optional("stage", component.stage.as_ref()),
        component.at.map(|at| ("at", point(at))),
        rotation(component.rot),
        component.mirror.then(|| ("mirror", "true".to_owned())),
    ])
}

fn net(net: &Net) -> String {
    let wires: Vec<String> = net
        .wires
        .iter()
        .map(|[x1, y1, x2, y2]| format!("[{x1}, {y1}, {x2}, {y2}]"))
        .collect();
    let flags: Vec<String> = net
        .flags
        .iter()
        .map(|flag| line(vec![Some(("at", point(flag.at))), rotation(flag.rot)]))
        .collect();
    line(vec![
        text("name", &net.name),
        text("class", &net.class),
        (!wires.is_empty()).then(|| ("wires", format!("[{}]", wires.join(", ")))),
        (!flags.is_empty()).then(|| ("flags", format!("[{}]", flags.join(", ")))),
    ])
}

fn termination(termination: &Termination) -> String {
    line(vec![
        text("kind", &termination.kind),
        optional("resistance", termination.resistance.as_ref()),
        optional("inductance", termination.inductance.as_ref()),
        optional("capacitance", termination.capacitance.as_ref()),
        optional("resonance", termination.resonance.as_ref()),
        optional("q", termination.q.as_ref()),
        optional("part", termination.part.as_ref()),
    ])
}

fn port(port: &Port) -> String {
    line(vec![
        text("name", &port.name),
        text("kind", &port.kind),
        text("net", &port.net),
        port.source
            .as_ref()
            .map(|source| ("source", termination(source))),
        port.load.as_ref().map(|load| ("load", termination(load))),
        optional("voltage", port.voltage.as_ref()),
        optional("resistance", port.resistance.as_ref()),
        optional("level", port.level.as_ref()),
        port.at.map(|at| ("at", point(at))),
        rotation(port.rot),
    ])
}

fn probe(probe: &Probe) -> String {
    line(vec![
        text("name", &probe.name),
        optional("net", probe.net.as_ref()),
        optional("minus", probe.minus.as_ref()),
        optional("through", probe.through.as_ref()),
        probe.at.map(|at| ("at", point(at))),
    ])
}

/// The single sheet's places: its lists one item per line like the
/// circuit's own, a step further in, in the same orders.
fn single(places: &Places) -> String {
    let mut components: Vec<_> = places.components.iter().collect();
    components.sort_by(|a, b| natural_order(&a.reference, &b.reference));
    let components: Vec<String> = components
        .into_iter()
        .map(|placed| {
            line(vec![
                text("ref", &placed.reference),
                Some(("at", point(placed.at))),
                rotation(placed.rot),
                placed.mirror.then(|| ("mirror", "true".to_owned())),
            ])
        })
        .collect();
    let mut nets: Vec<_> = places.nets.iter().collect();
    nets.sort_by(|a, b| natural_order(&a.name, &b.name));
    let nets: Vec<String> = nets
        .into_iter()
        .map(|drawn| {
            let wires: Vec<String> = drawn
                .wires
                .iter()
                .map(|[x1, y1, x2, y2]| format!("[{x1}, {y1}, {x2}, {y2}]"))
                .collect();
            let flags: Vec<String> = drawn
                .flags
                .iter()
                .map(|flag| line(vec![Some(("at", point(flag.at))), rotation(flag.rot)]))
                .collect();
            line(vec![
                text("name", &drawn.name),
                (!wires.is_empty()).then(|| ("wires", format!("[{}]", wires.join(", ")))),
                (!flags.is_empty()).then(|| ("flags", format!("[{}]", flags.join(", ")))),
            ])
        })
        .collect();
    let put = |put: &super::Put| {
        line(vec![
            text("name", &put.name),
            Some(("at", point(put.at))),
            rotation(put.rot),
        ])
    };
    let lists = [
        ("components", components),
        ("nets", nets),
        ("ports", places.ports.iter().map(put).collect()),
        ("probes", places.probes.iter().map(put).collect()),
    ];
    let mut out = String::from("{\n");
    for (index, (key, items)) in lists.iter().enumerate() {
        let end = if index + 1 == lists.len() {
            "\n"
        } else {
            ",\n"
        };
        if items.is_empty() {
            out.push_str(&format!("    {}: []{end}", quoted(key)));
        } else {
            out.push_str(&format!("    {}: [\n      ", quoted(key)));
            out.push_str(&items.join(",\n      "));
            out.push_str(&format!("\n    ]{end}"));
        }
    }
    out.push_str("  }");
    out
}

/// A list with one item per line, or `[]`.
fn list(out: &mut String, key: &str, items: Vec<String>, last: bool) {
    let end = if last { "\n" } else { ",\n" };
    if items.is_empty() {
        out.push_str(&format!("  {}: []{end}", quoted(key)));
        return;
    }
    out.push_str(&format!("  {}: [\n    ", quoted(key)));
    out.push_str(&items.join(",\n    "));
    out.push_str(&format!("\n  ]{end}"));
}

impl Circuit {
    /// The circuit as the text of its file.
    pub fn to_json(&self) -> String {
        let mut out = format!("{{\n  \"format\": {},\n", self.format);
        out.push_str(&format!("  \"name\": {},\n", quoted(&self.name)));
        if !self.description.is_empty() {
            out.push_str(&format!(
                "  \"description\": {},\n",
                quoted(&self.description)
            ));
        }
        if let Some(origin) = &self.origin {
            let mut fields = vec![text("source", &origin.source), text("how", &origin.how)];
            if !origin.checked.is_empty() {
                fields.push(text("checked", &origin.checked));
            }
            out.push_str(&format!("  \"origin\": {},\n", line(fields)));
        }
        let stages = self
            .stages
            .iter()
            .map(|stage| line(vec![text("id", &stage.id), text("name", &stage.name)]))
            .collect();
        list(&mut out, "stages", stages, false);

        let mut components: Vec<&Component> = self.components.iter().collect();
        components.sort_by(|a, b| natural_order(&a.reference, &b.reference));
        list(
            &mut out,
            "components",
            components.into_iter().map(component).collect(),
            false,
        );

        // Every net that is used is written, so its class is there to read.
        let mut nets: Vec<Net> = self.nets.clone();
        for name in self.used_nets() {
            if !nets.iter().any(|net| net.name == name) {
                nets.push(Net {
                    name,
                    class: "signal".to_owned(),
                    wires: Vec::new(),
                    flags: Vec::new(),
                });
            }
        }
        nets.sort_by(|a, b| natural_order(&a.name, &b.name));
        list(&mut out, "nets", nets.iter().map(net).collect(), false);

        let mut controls: Vec<_> = self.controls.iter().collect();
        controls.sort_by(|a, b| natural_order(&a.reference, &b.reference));
        let controls = controls
            .into_iter()
            .map(|control| {
                line(vec![
                    text("ref", &control.reference),
                    text("name", &control.name),
                    Some(("setting", setting(&control.setting))),
                ])
            })
            .collect();
        list(&mut out, "controls", controls, false);
        list(
            &mut out,
            "ports",
            self.ports.iter().map(port).collect(),
            false,
        );
        list(
            &mut out,
            "probes",
            self.probes.iter().map(probe).collect(),
            self.single.is_none(),
        );
        if let Some(places) = &self.single {
            debug_assert!(!places.shown, "a copy made to look at is never written");
            out.push_str(&format!("  \"single\": {}\n", single(places)));
        }
        out.push_str("}\n");
        out
    }

    /// The name of every net a pin, port or probe is on, each once.
    pub fn used_nets(&self) -> Vec<String> {
        let pins = self
            .components
            .iter()
            .flat_map(|component| component.pins.values().flatten());
        let ports = self.ports.iter().map(|port| &port.net);
        let mut names: Vec<String> = pins.chain(ports).cloned().collect();
        names.sort_by(|a, b| natural_order(a, b));
        names.dedup();
        names
    }
}
