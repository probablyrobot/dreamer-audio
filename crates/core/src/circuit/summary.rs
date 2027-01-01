//! A circuit as text an agent can take in at once: components by stage,
//! nets, controls, ports and probes, one line each. And one component or
//! net in full.

use std::fmt::Write as _;

use super::{Circuit, Component, Port, Setting, kind_named, natural_order, split_reference};

fn count(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// A component's pins in the order of its kind: `c=vcc b=in e=-`.
fn pins(component: &Component) -> String {
    let known = kind_named(&component.kind);
    let mut pins: Vec<(&String, &Option<String>)> = component.pins.iter().collect();
    pins.sort_by_key(|(pin, _)| (known.map_or(usize::MAX, |kind| kind.pin_order(pin)), *pin));
    let pins: Vec<String> = pins
        .into_iter()
        .map(|(pin, net)| format!("{pin}={}", net.as_deref().unwrap_or("-")))
        .collect();
    pins.join(" ")
}

fn component_line(component: &Component) -> String {
    let texts = [&component.value, &component.model, &component.part];
    let mut line = format!("  {} {}", component.reference, component.kind);
    for text in texts.into_iter().flatten() {
        let _ = write!(line, " {text}");
    }
    let _ = write!(line, "  {}", pins(component));
    line
}

fn port_line(port: &Port) -> String {
    let mut line = format!("  {} {} on {}", port.name, port.kind, port.net);
    for (word, termination) in [("source", &port.source), ("load", &port.load)] {
        if let Some(termination) = termination {
            let _ = write!(line, ", {word} {}", termination.kind);
            let parts = [
                ("R", &termination.resistance),
                ("L", &termination.inductance),
                ("C", &termination.capacitance),
                ("fs", &termination.resonance),
                ("Q", &termination.q),
                ("part", &termination.part),
            ];
            for (letter, value) in parts {
                if let Some(value) = value {
                    let _ = write!(line, " {letter}={value}");
                }
            }
        }
    }
    if let Some(voltage) = &port.voltage {
        let _ = write!(line, ", {voltage} V");
    }
    if let Some(resistance) = &port.resistance {
        let _ = write!(line, ", R={resistance}");
    }
    if let Some(level) = &port.level {
        let _ = write!(line, ", at most {level} V peak");
    }
    line
}

impl Circuit {
    /// Everything on a net: `C1.2`, `Q1.b`, then `port in`.
    fn on_net(&self, net: &str) -> Vec<String> {
        let mut components: Vec<&Component> = self.components.iter().collect();
        components.sort_by(|a, b| natural_order(&a.reference, &b.reference));
        let mut on = Vec::new();
        for component in components {
            let known = kind_named(&component.kind);
            let mut pins: Vec<&String> = component
                .pins
                .iter()
                .filter(|(_, to)| to.as_deref() == Some(net))
                .map(|(pin, _)| pin)
                .collect();
            pins.sort_by_key(|pin| (known.map_or(usize::MAX, |kind| kind.pin_order(pin)), *pin));
            on.extend(
                pins.into_iter()
                    .map(|pin| format!("{}.{pin}", component.reference)),
            );
        }
        for port in self.ports.iter().filter(|port| port.net == net) {
            on.push(format!("port {}", port.name));
        }
        on
    }

    fn class_of(&self, net: &str) -> &str {
        self.nets
            .iter()
            .find(|line| line.name == net)
            .map_or("signal", |line| line.class.as_str())
    }

    fn net_names(&self) -> Vec<String> {
        let mut names = self.used_nets();
        for net in &self.nets {
            if !names.contains(&net.name) {
                names.push(net.name.clone());
            }
        }
        names.sort_by(|a, b| natural_order(a, b));
        names
    }

    /// The whole circuit, briefly.
    pub fn summary(&self) -> String {
        let mut out = String::new();
        let title = if self.name.is_empty() {
            "Circuit"
        } else {
            &self.name
        };
        let _ = match self.description.as_str() {
            "" => writeln!(out, "{title}"),
            description => writeln!(out, "{title}: {description}"),
        };
        if let Some(origin) = &self.origin {
            let _ = writeln!(out, "{}", origin.said());
        }
        let nets = self.net_names();
        let _ = writeln!(
            out,
            "{}, {}, {}, {}, {}",
            count(self.components.len(), "component"),
            count(nets.len(), "net"),
            count(self.controls.len(), "control"),
            count(self.ports.len(), "port"),
            count(self.probes.len(), "probe")
        );
        let problems = self.problems();
        if !problems.is_empty() {
            let _ = writeln!(
                out,
                "{} (daudio circuit check)",
                count(problems.len(), "problem")
            );
        }

        let mut components: Vec<&Component> = self.components.iter().collect();
        components.sort_by(|a, b| natural_order(&a.reference, &b.reference));
        let stage = |id: Option<&str>, heading: String, out: &mut String| {
            let inside: Vec<&&Component> = components
                .iter()
                .filter(|component| match id {
                    Some(id) => component.stage.as_deref() == Some(id),
                    None => !self
                        .stages
                        .iter()
                        .any(|stage| Some(&stage.id) == component.stage.as_ref()),
                })
                .collect();
            if inside.is_empty() && id.is_none() {
                return;
            }
            let _ = writeln!(out, "\n{heading}");
            for component in inside {
                let _ = writeln!(out, "{}", component_line(component));
            }
        };
        for known in &self.stages {
            stage(
                Some(&known.id),
                format!("Stage {}: {}", known.id, known.name),
                &mut out,
            );
        }
        stage(None, "No stage".to_owned(), &mut out);

        if !nets.is_empty() {
            let _ = writeln!(out, "\nNets");
            for net in &nets {
                let class = match self.class_of(net) {
                    "signal" => String::new(),
                    class => format!(" ({class})"),
                };
                let _ = writeln!(out, "  {net}{class}: {}", self.on_net(net).join(" "));
            }
        }
        if !self.controls.is_empty() {
            let _ = writeln!(out, "\nControls");
            for control in &self.controls {
                let setting = match &control.setting {
                    Setting::Rotation(turn) => turn.to_string(),
                    Setting::Position(position) => position.clone(),
                };
                let _ = writeln!(out, "  {} {}: {setting}", control.reference, control.name);
            }
        }
        if !self.ports.is_empty() {
            let _ = writeln!(out, "\nPorts");
            for port in &self.ports {
                let _ = writeln!(out, "{}", port_line(port));
            }
        }
        if !self.probes.is_empty() {
            let _ = writeln!(out, "\nProbes");
            for probe in &self.probes {
                let what = match (&probe.net, &probe.minus, &probe.through) {
                    (Some(net), Some(minus), _) => format!("between {net} and {minus}"),
                    (Some(net), None, _) => format!("on {net}"),
                    (None, _, Some(through)) => format!("through {through}"),
                    _ => "on nothing".to_owned(),
                };
                let _ = writeln!(out, "  {}: {what}", probe.name);
            }
        }
        out
    }

    /// One component (`Q1`) or one net (`vcc`, or `net:vcc` when a
    /// component has the same name) in full. `None` if there is neither.
    pub fn detail(&self, item: &str) -> Option<String> {
        let mut out = String::new();
        let component = self.components.iter().find(|c| c.reference == item);
        if let Some(component) = component {
            let phrase = kind_named(&component.kind).map_or(component.kind.as_str(), |k| k.phrase);
            let _ = writeln!(out, "{} is {phrase}", component.reference);
            let stage = component.stage.as_ref().map(|id| {
                match self.stages.iter().find(|stage| stage.id == *id) {
                    Some(stage) => format!("{id} ({})", stage.name),
                    None => id.clone(),
                }
            });
            let place = component.at.map(|at| {
                let mut place = format!("{}, {}", at[0], at[1]);
                if component.rot != 0 {
                    let _ = write!(place, ", turned {}", component.rot);
                }
                if component.mirror {
                    place.push_str(", mirrored");
                }
                place
            });
            let fields = [
                ("value", component.value.clone()),
                ("model", component.model.clone()),
                ("part", component.part.clone()),
                ("stage", stage),
                ("at", place),
            ];
            for (word, text) in fields {
                if let Some(text) = text {
                    let _ = writeln!(out, "  {word}: {text}");
                }
            }
            let device = split_reference(item).map_or(item, |(device, _)| device);
            if let Some(control) = self.controls.iter().find(|c| c.reference == device) {
                let setting = match &control.setting {
                    Setting::Rotation(turn) => turn.to_string(),
                    Setting::Position(position) => position.clone(),
                };
                let _ = writeln!(out, "  control: {} at {setting}", control.name);
            }
            let known = kind_named(&component.kind);
            let mut pins: Vec<(&String, &Option<String>)> = component.pins.iter().collect();
            pins.sort_by_key(|(pin, _)| {
                (known.map_or(usize::MAX, |kind| kind.pin_order(pin)), *pin)
            });
            for (pin, net) in pins {
                let _ = match net {
                    None => writeln!(out, "  pin {pin}: not connected"),
                    Some(net) => {
                        let me = format!("{item}.{pin}");
                        let others: Vec<String> = self
                            .on_net(net)
                            .into_iter()
                            .filter(|other| *other != me)
                            .collect();
                        let with = if others.is_empty() {
                            "alone".to_owned()
                        } else {
                            format!("with {}", others.join(" "))
                        };
                        writeln!(out, "  pin {pin}: {net}, {with}")
                    }
                };
            }
            for probe in self
                .probes
                .iter()
                .filter(|p| p.through.as_deref() == Some(item))
            {
                let _ = writeln!(
                    out,
                    "  probe: {} measures the current through it",
                    probe.name
                );
            }
            return Some(out);
        }

        let net = item.strip_prefix("net:").unwrap_or(item);
        if !self.net_names().iter().any(|name| name == net) {
            return None;
        }
        let _ = writeln!(out, "{net} is a {} net", self.class_of(net));
        let on = self.on_net(net);
        let _ = writeln!(
            out,
            "  on it: {}",
            if on.is_empty() {
                "nothing".to_owned()
            } else {
                on.join(" ")
            }
        );
        for probe in &self.probes {
            if probe.net.as_deref() == Some(net) || probe.minus.as_deref() == Some(net) {
                let _ = writeln!(out, "  probe: {}", probe.name);
            }
        }
        if let Some(line) = self.nets.iter().find(|line| line.name == net) {
            if !line.wires.is_empty() {
                let wires: Vec<String> = line
                    .wires
                    .iter()
                    .map(|[x1, y1, x2, y2]| format!("{x1},{y1},{x2},{y2}"))
                    .collect();
                let _ = writeln!(out, "  wires: {}", wires.join(" "));
            }
            if !line.flags.is_empty() {
                let flags: Vec<String> = line
                    .flags
                    .iter()
                    .map(|flag| format!("{},{}", flag.at[0], flag.at[1]))
                    .collect();
                let _ = writeln!(out, "  marked at: {}", flags.join(" "));
            }
        }
        Some(out)
    }
}
