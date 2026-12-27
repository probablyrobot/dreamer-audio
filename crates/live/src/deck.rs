//! A netlist read as the parts the live engine knows. The text is the
//! one `daudio-core` makes for ngspice: an element a line, numbers
//! written out, models and subcircuits at its head.

use std::collections::BTreeSet;

/// One element of a netlist, between nodes named as the netlist names
/// them. Ground is `0`.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    Resistor {
        name: String,
        a: String,
        b: String,
        ohms: f64,
    },
    Capacitor {
        name: String,
        a: String,
        b: String,
        farads: f64,
    },
    Inductor {
        name: String,
        a: String,
        b: String,
        henries: f64,
    },
    /// A source of a fixed voltage, or the one that is the input.
    Source {
        name: String,
        a: String,
        b: String,
        volts: f64,
        driven: bool,
    },
    /// An ideal op-amp: no current into its inputs, and whatever its
    /// output must give to hold them at one voltage.
    OpAmp {
        name: String,
        plus: String,
        minus: String,
        out: String,
    },
}

impl Element {
    pub fn name(&self) -> &str {
        match self {
            Self::Resistor { name, .. }
            | Self::Capacitor { name, .. }
            | Self::Inductor { name, .. }
            | Self::Source { name, .. }
            | Self::OpAmp { name, .. } => name,
        }
    }
}

/// What the text alone does not say.
#[derive(Debug, Clone, Default)]
pub struct Hints<'a> {
    /// The source that is the input, by its name in the netlist.
    pub input: &'a str,
    /// The subcircuits that are op-amps, by their elements' names: their
    /// nodes are the non-inverting input, the inverting input, the two
    /// supplies and the output.
    pub opamps: BTreeSet<&'a str>,
}

/// A netlist as elements.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Deck {
    pub elements: Vec<Element>,
    /// What this stage of the engine cannot play: the element's name as
    /// the netlist has it, and why. A deck with any is not compiled.
    pub refused: Vec<(String, String)>,
}

/// A number as SPICE writes it: `1e4`, `4.7k`, `5Meg`, `100n`.
pub fn number(text: &str) -> Option<f64> {
    if let Ok(value) = text.parse::<f64>() {
        return value.is_finite().then_some(value);
    }
    let lower = text.to_ascii_lowercase();
    let digits = lower
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | 'e')))
        .unwrap_or(lower.len());
    // An `e` that ends the digits is no exponent.
    let (mut head, mut tail) = lower.split_at(digits);
    if head.ends_with('e') {
        head = &head[..head.len() - 1];
        tail = &lower[head.len()..];
    }
    let value: f64 = head.parse().ok()?;
    let scale = if tail.starts_with("meg") {
        1e6
    } else {
        match tail.chars().next()? {
            't' => 1e12,
            'g' => 1e9,
            'k' => 1e3,
            'm' => 1e-3,
            'u' => 1e-6,
            'n' => 1e-9,
            'p' => 1e-12,
            'f' => 1e-15,
            _ => return None,
        }
    };
    Some(value * scale)
}

impl Deck {
    /// Reads a netlist. Lines that describe models are passed over: what
    /// uses one is an element this stage refuses, or an op-amp, which
    /// this stage takes as ideal.
    pub fn read(text: &str, hints: &Hints<'_>) -> Self {
        let mut deck = Self::default();
        let mut inside = false;
        for line in text.lines() {
            let line = line.trim();
            let lower = line.to_ascii_lowercase();
            if lower.starts_with(".subckt") {
                inside = true;
                continue;
            }
            if lower.starts_with(".ends") {
                inside = false;
                continue;
            }
            if inside
                || line.is_empty()
                || line.starts_with('*')
                || line.starts_with('+')
                || line.starts_with('.')
            {
                continue;
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            let name = words[0].to_ascii_lowercase();
            let node = |at: usize| words.get(at).map(|word| word.to_ascii_lowercase());
            let two = |deck: &mut Self, what: &str| -> Option<(String, String, f64)> {
                match (node(1), node(2), words.get(3).and_then(|word| number(word))) {
                    (Some(a), Some(b), Some(value)) if value > 0.0 => Some((a, b, value)),
                    _ => {
                        deck.refused
                            .push((name.clone(), format!("its {what} cannot be read: `{line}`")));
                        None
                    }
                }
            };
            match name.chars().next() {
                Some('r') => {
                    if let Some((a, b, ohms)) = two(&mut deck, "resistance") {
                        deck.elements.push(Element::Resistor { name, a, b, ohms });
                    }
                }
                Some('c') => {
                    if let Some((a, b, farads)) = two(&mut deck, "capacitance") {
                        deck.elements
                            .push(Element::Capacitor { name, a, b, farads });
                    }
                }
                Some('l') => {
                    if let Some((a, b, henries)) = two(&mut deck, "inductance") {
                        deck.elements.push(Element::Inductor {
                            name,
                            a,
                            b,
                            henries,
                        });
                    }
                }
                Some('v') => {
                    // `V_9V vcc 0 DC 9e0`, `V_in in 0 DC 0 AC 1`.
                    let volts = words
                        .iter()
                        .position(|word| word.eq_ignore_ascii_case("dc"))
                        .and_then(|at| words.get(at + 1))
                        .and_then(|word| number(word));
                    match (node(1), node(2), volts) {
                        (Some(a), Some(b), Some(volts)) => {
                            let driven = name == hints.input.to_ascii_lowercase();
                            deck.elements.push(Element::Source {
                                name,
                                a,
                                b,
                                volts: if driven { 0.0 } else { volts },
                                driven,
                            });
                        }
                        _ => deck.refused.push((
                            name,
                            format!("it is not a source of a fixed voltage: `{line}`"),
                        )),
                    }
                }
                Some('x')
                    if hints
                        .opamps
                        .iter()
                        .any(|one| one.eq_ignore_ascii_case(&name)) =>
                {
                    match (node(1), node(2), node(5)) {
                        (Some(plus), Some(minus), Some(out)) if words.len() == 7 => {
                            deck.elements.push(Element::OpAmp {
                                name,
                                plus,
                                minus,
                                out,
                            });
                        }
                        _ => deck
                            .refused
                            .push((name, format!("it is not an op-amp of five pins: `{line}`"))),
                    }
                }
                Some(letter) => {
                    let what = match letter {
                        'd' => "a diode",
                        'q' => "a bipolar transistor",
                        'j' => "a JFET",
                        'm' => "a MOSFET",
                        'k' => "coupled windings",
                        'x' => "a subcircuit that is not an op-amp",
                        'b' | 'e' | 'f' | 'g' | 'h' => "a controlled source",
                        'i' => "a current source",
                        _ => "an element of a kind it does not know",
                    };
                    deck.refused.push((
                        name,
                        format!("{what}: the live engine plays linear circuits only so far"),
                    ));
                }
                None => {}
            }
        }
        if !hints.input.is_empty()
            && !deck
                .elements
                .iter()
                .any(|element| matches!(element, Element::Source { driven: true, .. }))
        {
            deck.refused.push((
                hints.input.to_ascii_lowercase(),
                "the source that is the input is not in the netlist".to_owned(),
            ));
        }
        deck
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_as_spice_writes_them() {
        for (text, value) in [
            ("1e4", 1e4),
            ("2.50001e5", 2.50001e5),
            ("4.7k", 4700.0),
            ("5Meg", 5e6),
            ("100n", 1e-7),
            ("2p", 2e-12),
            ("1m", 1e-3),
            ("9e0", 9.0),
        ] {
            let read = number(text).unwrap_or_else(|| panic!("{text}"));
            assert!(
                (read - value).abs() <= 1e-12 * value.abs(),
                "{text}: {read}"
            );
        }
        assert_eq!(number("abc"), None);
        assert_eq!(number("1x"), None);
    }

    #[test]
    fn a_netlist_is_read_and_what_cannot_be_played_is_refused_by_name() {
        let text = "* A stage\n.model D_SIGNAL D(IS=2.5n N=1.75)\n.subckt OPAMP_AUDIO inp inn vp vn out\n\
                    Rid inp inn 5Meg\nDhi x chi D_CLAMP\n.ends OPAMP_AUDIO\n\
                    V_in in 0 DC 0 AC 1\nV_9V vcc 0 DC 9e0\nR1 in a 1e4\nC1 a 0 1e-8\nL1 a b 2.5e0\n\
                    RV1_lo a w 5.0001e4\nX_U1a p m vcc 0 out OPAMP_AUDIO\nD1 a b D_SIGNAL\nQ1 c b e QN\n";
        let deck = Deck::read(
            text,
            &Hints {
                input: "V_in",
                opamps: BTreeSet::from(["X_U1a"]),
            },
        );
        assert_eq!(deck.elements.len(), 7);
        assert_eq!(
            deck.elements[0],
            Element::Source {
                name: "v_in".to_owned(),
                a: "in".to_owned(),
                b: "0".to_owned(),
                volts: 0.0,
                driven: true
            }
        );
        assert!(
            matches!(&deck.elements[1], Element::Source { volts, driven: false, .. } if *volts == 9.0)
        );
        assert_eq!(
            deck.elements[6],
            Element::OpAmp {
                name: "x_u1a".to_owned(),
                plus: "p".to_owned(),
                minus: "m".to_owned(),
                out: "out".to_owned()
            }
        );
        // The subcircuit's own lines are not elements of the circuit.
        assert!(deck.elements.iter().all(|element| element.name() != "rid"));
        let refused: Vec<&str> = deck.refused.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(refused, ["d1", "q1"]);
        assert!(
            deck.refused[0].1.starts_with("a diode: "),
            "{:?}",
            deck.refused
        );
        // An op-amp nobody said is one is not guessed to be.
        let unsaid = Deck::read(
            text,
            &Hints {
                input: "V_in",
                opamps: BTreeSet::new(),
            },
        );
        assert!(
            unsaid
                .refused
                .iter()
                .any(|(name, why)| name == "x_u1a" && why.contains("subcircuit"))
        );
    }
}
