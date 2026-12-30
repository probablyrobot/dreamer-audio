//! Files brought in that are unlike the ones the readers were written
//! against: a netlist whose supply is on a node called `in` or `out`, a
//! schematic whose ground goes by a name of its own, whose references
//! are not references here and whose rails say no voltage, and a
//! reference held by 100 nF. Nothing in the product may be tuned to the
//! circuits we have (`AGENTS.md`): each of these comes in, and what was
//! decided for it is said.
//!
//! The awkward circuits that go through everything derived from a
//! circuit are `any_circuit.rs`.

use daudio_core::circuit::Circuit;
use daudio_core::import::kicad::{self, Sheets};
use daudio_core::import::{Asked, Read, spice};
use daudio_core::models::Library;

/// The circuit a reading makes: every operation of it carried out.
fn made(read: &Read) -> Circuit {
    let empty = Circuit::from_json("{\"format\": 1, \"name\": \"empty\"}").unwrap();
    empty
        .changed_by(&read.ops)
        .unwrap_or_else(|said| panic!("{said:?}"))
        .0
}

fn netlist(text: &str, asked: &Asked) -> Read {
    spice::read(text, Library::generic(), asked).unwrap()
}

fn schematic(text: &str, asked: &Asked) -> Result<Read, String> {
    kicad::read(text, "it", &Sheets::default(), Library::generic(), asked).map(|read| read.0)
}

fn ports(circuit: &Circuit) -> Vec<(&str, &str, &str)> {
    circuit
        .ports
        .iter()
        .map(|port| (port.name.as_str(), port.kind.as_str(), port.net.as_str()))
        .collect()
}

fn class<'a>(circuit: &'a Circuit, net: &str) -> &'a str {
    circuit
        .nets
        .iter()
        .find(|known| known.name == net)
        .map_or("none", |known| known.class.as_str())
}

fn has(lines: &[String], part: &str) {
    assert!(
        lines.iter().any(|line| line.contains(part)),
        "no `{part}` in:\n{}",
        lines.join("\n")
    );
}

fn said(input: &str, output: &str) -> Asked {
    Asked {
        input: Some(input.to_owned()),
        output: Some(output.to_owned()),
        ..Asked::default()
    }
}

/// A divider from a supply, and a capacitor on to a load.
fn divider(supply: &str) -> String {
    format!(
        "* A divider\nVfeed {supply} 0 24\nVsig drive 0 AC 1\nR1 {supply} mid 3.3k\n\
         R2 mid 0 1.5k\nC1 drive mid 2.2u\nC2 mid tap 1u\nR3 tap 0 47k\n.end\n"
    )
}

#[test]
fn a_netlist_whose_supply_is_on_a_node_called_in_or_out_comes_in() {
    // The supply keeps its node's name, and the port that would have
    // had that name has another; which is said.
    let read = netlist(&divider("out"), &said("drive", "tap"));
    let circuit = made(&read);
    assert_eq!(circuit.problems(), Vec::new());
    assert_eq!(
        ports(&circuit),
        [
            ("in", "input", "drive"),
            ("out_2", "output", "tap"),
            ("out", "supply", "out")
        ]
    );
    has(
        &read.notes,
        "the output's port is called out_2: a supply of the file is called out",
    );
    let read = netlist(&divider("in"), &said("drive", "tap"));
    let circuit = made(&read);
    assert_eq!(circuit.problems(), Vec::new());
    assert_eq!(
        ports(&circuit),
        [
            ("in_2", "input", "drive"),
            ("out", "output", "tap"),
            ("in", "supply", "in")
        ]
    );
    // With nothing said and no signal anywhere, a node a supply holds is
    // not taken for the input by its name: none is found, and that is
    // said.
    let steady = "* Steady\nVfeed in 0 24\nR1 in mid 3.3k\nR2 mid 0 1.5k\nC2 mid out 1u\n\
                  R3 out 0 47k\n.end\n";
    let read = netlist(steady, &Asked::default());
    has(&read.left, "no input was found");
    let circuit = made(&read);
    assert_eq!(
        ports(&circuit),
        [("out", "output", "out"), ("in", "supply", "in")]
    );
    assert_eq!(class(&circuit, "in"), "supply");
}

/// A KiCad schematic written out for a test: symbols of a few kinds,
/// joined by labels on their pins and by power symbols.
#[derive(Default)]
struct Drawn {
    powers: Vec<String>,
    body: String,
    count: usize,
}

impl Drawn {
    fn symbol(&mut self, lib: &str, reference: &str, value: &str, at: [f64; 2]) {
        self.count += 1;
        self.body.push_str(&format!(
            "(symbol (lib_id \"{lib}\") (at {} {} 0) (unit 1) (uuid \"u{}\")\n\
             (property \"Reference\" \"{reference}\" (at 0 0 0))\n\
             (property \"Value\" \"{value}\" (at 0 0 0)))\n",
            at[0], at[1], self.count
        ));
    }
    fn label(&mut self, name: &str, at: [f64; 2]) {
        self.body
            .push_str(&format!("(label \"{name}\" (at {} {} 0))\n", at[0], at[1]));
    }
    /// A resistor or a capacitor standing at `at`, between two nets.
    fn two(&mut self, lib: &str, reference: &str, value: &str, at: [f64; 2], nets: [&str; 2]) {
        self.symbol(lib, reference, value, at);
        self.on(nets[0], [at[0], at[1] - 3.81]);
        self.on(nets[1], [at[0], at[1] + 3.81]);
    }
    /// A transistor at `at`, its base, collector and emitter on nets.
    fn npn(&mut self, reference: &str, value: &str, at: [f64; 2], nets: [&str; 3]) {
        self.symbol("Device:Q_NPN_BCE", reference, value, at);
        self.on(nets[0], [at[0] - 5.08, at[1]]);
        self.on(nets[1], [at[0] + 2.54, at[1] - 5.08]);
        self.on(nets[2], [at[0] + 2.54, at[1] + 5.08]);
    }
    /// A net at a point: a label, or for a name that starts with `!` a
    /// power symbol of the rest of the name.
    fn on(&mut self, net: &str, at: [f64; 2]) {
        match net.strip_prefix('!') {
            Some(power) => {
                if !self.powers.iter().any(|known| known == power) {
                    self.powers.push(power.to_owned());
                }
                self.count += 1;
                self.symbol(
                    &format!("power:{power}"),
                    &format!("#PWR{}", self.count),
                    power,
                    at,
                );
            }
            None => self.label(net, at),
        }
    }
    fn text(&self) -> String {
        let two = |name: &str, words: &str| {
            format!(
                "(symbol \"Device:{name}\" (property \"ki_keywords\" \"{words}\" (at 0 0 0))\n\
                 (symbol \"{name}_1_1\"\n\
                 (pin passive line (at 0 3.81 0) (length 1.27) (name \"~\") (number \"1\"))\n\
                 (pin passive line (at 0 -3.81 0) (length 1.27) (name \"~\") (number \"2\"))))\n"
            )
        };
        let mut lib = two("R", "R res resistor") + &two("C", "cap capacitor");
        lib.push_str(
            "(symbol \"Device:Q_NPN_BCE\" (property \"ki_keywords\" \"transistor NPN\" (at 0 0 0))\n\
             (symbol \"Q_NPN_BCE_1_1\"\n\
             (pin passive line (at -5.08 0 0) (length 1.27) (name \"B\") (number \"1\"))\n\
             (pin passive line (at 2.54 5.08 0) (length 1.27) (name \"C\") (number \"2\"))\n\
             (pin passive line (at 2.54 -5.08 0) (length 1.27) (name \"E\") (number \"3\"))))\n",
        );
        for power in &self.powers {
            lib.push_str(&format!(
                "(symbol \"power:{power}\" (power) (property \"ki_keywords\" \"global power\" (at 0 0 0))\n\
                 (symbol \"{power}_1_1\"\n\
                 (pin passive line (at 0 0 0) (length 1.27) (name \"{power}\") (number \"1\"))))\n"
            ));
        }
        format!(
            "(kicad_sch (version 20250114) (generator \"dreamer-audio-tests\")\n\
             (uuid \"u0\") (paper \"A4\")\n(lib_symbols\n{lib})\n{})\n",
            self.body
        )
    }
}

fn follower(ground: &str, rail: &str, held: &str, first: &str, second: &str) -> String {
    let mut drawn = Drawn::default();
    drawn.two("Device:R", "R1", "3k3", [100.0, 60.0], [rail, held]);
    drawn.two("Device:C", "C1", "22uF", [110.0, 60.0], [held, ground]);
    drawn.two("Device:R", "R2", "470k", [120.0, 60.0], [held, "b"]);
    drawn.two("Device:R", "R3", "22k", [130.0, 60.0], [held, "c"]);
    drawn.npn(first, "QN_SMALL", [140.0, 100.0], ["b", "c", "e"]);
    drawn.npn(second, "QN_SMALL", [160.0, 100.0], ["c", held, "tap"]);
    drawn.two("Device:R", "R4", "1k5", [170.0, 60.0], ["e", ground]);
    drawn.two("Device:R", "R5", "10k", [180.0, 60.0], ["tap", ground]);
    drawn.two("Device:C", "C2", "100n", [190.0, 60.0], ["drive", "b"]);
    drawn.text()
}

#[test]
fn a_schematic_whose_ground_goes_by_another_name_comes_in_and_says_so() {
    // A power symbol nobody's list of grounds has, and a plain label.
    for ground in ["!GNDPWR", "com"] {
        let text = follower(ground, "!+24V", "held", "Q1", "Q2");
        let read = schematic(&text, &said("drive", "tap")).unwrap();
        has(&read.left, "no ground was found");
        has(&read.left, "say which net it is (ground=NAME)");
        // It comes in, with no ground: the circuit's own checks say so.
        let circuit = made(&read);
        assert_eq!(circuit.components.len(), 9, "{ground}");
        assert!(
            circuit
                .problems()
                .iter()
                .any(|problem| problem.to_string().contains("ground")),
            "{:?}",
            circuit.problems()
        );
        // Said, it is the ground, and the circuit is whole.
        let name = ground.trim_start_matches('!');
        let asked = Asked {
            ground: Some(name.to_owned()),
            ..said("drive", "tap")
        };
        let read = schematic(&text, &asked).unwrap();
        assert!(
            !read.left.iter().any(|line| line.contains("ground")),
            "{:?}",
            read.left
        );
        has(&read.notes, &format!("{name} is the ground here"));
        let circuit = made(&read);
        assert_eq!(circuit.problems(), Vec::new(), "{ground}");
        assert_eq!(class(&circuit, "gnd"), "ground");
        assert_eq!(class(&circuit, "held"), "supply");
    }
    // A ground that is said and is not there.
    let asked = Asked {
        ground: Some("nowhere".to_owned()),
        ..said("drive", "tap")
    };
    assert_eq!(
        schematic(&follower("com", "!+24V", "held", "Q1", "Q2"), &asked).unwrap_err(),
        "the ground is said to be nowhere, and no net is called that"
    );
    // A netlist's ground is node 0, whatever is said.
    assert_eq!(
        spice::read(&divider("rail"), Library::generic(), &asked).unwrap_err(),
        "the ground is said to be nowhere, and a netlist's ground is node 0: every voltage in \
         it is measured from there"
    );
}

#[test]
fn references_that_are_none_here_are_given_ones_that_are() {
    let text = follower("!GND", "!+24V", "held", "Q1A", "Q1B");
    let read = schematic(&text, &said("drive", "tap")).unwrap();
    assert_eq!(
        read.names,
        [
            ("Q1A".to_owned(), "Q1".to_owned()),
            ("Q1B".to_owned(), "Q2".to_owned())
        ]
    );
    let circuit = made(&read);
    assert_eq!(circuit.problems(), Vec::new());
    // A number that is taken, and small letters.
    let text = follower("!GND", "!+24V", "held", "Q2_1", "Q2").replace("\"R4\"", "\"r4\"");
    let read = schematic(&text, &said("drive", "tap")).unwrap();
    assert_eq!(
        read.names,
        [
            ("Q2_1".to_owned(), "Q1".to_owned()),
            ("r4".to_owned(), "R4".to_owned())
        ]
    );
    let circuit = made(&read);
    let mut references: Vec<&str> = circuit
        .components
        .iter()
        .map(|part| part.reference.as_str())
        .collect();
    references.sort_unstable();
    assert_eq!(
        references,
        ["C1", "C2", "Q1", "Q2", "R1", "R2", "R3", "R4", "R5"]
    );
}

#[test]
fn a_rail_whose_name_says_no_voltage_is_a_rail_and_is_said() {
    // `B+` and `HT` are no names anybody's list has: each is a power
    // symbol, which is what says that it is a rail.
    let text = follower("!GND", "!B+", "!HT", "Q1", "Q2");
    let read = schematic(&text, &said("drive", "tap")).unwrap();
    has(
        &read.left,
        "B+ and HT have a power symbol and no voltage in their names: it is a rail here; give \
         each a supply port with the voltage it has, unless the circuit feeds it itself",
    );
    let circuit = made(&read);
    assert_eq!(class(&circuit, "b+"), "supply");
    assert_eq!(class(&circuit, "ht"), "supply");
    // And what such a rail feeds through a resistor and a capacitor
    // holds is a rail of it.
    let text = follower("!GND", "!B+", "held", "Q1", "Q2");
    let read = schematic(&text, &said("drive", "tap")).unwrap();
    has(&read.notes, "held is taken as a rail of the supply");
    assert_eq!(class(&made(&read), "held"), "supply");
}

/// A JFET biased from a reference: two resistors from the supply to
/// the ground and a capacitor across the lower.
fn referenced(each: &str, farads: &str) -> String {
    format!(
        "* A reference\nVfeed rail 0 18\nVsig drive 0 AC 1\nR5 rail bias {each}\n\
         R6 bias 0 {each}\nC7 bias 0 {farads}\nR7 bias g 2.2Meg\nC1 drive g 22n\n\
         Q1 rail g s QN_SMALL\nR2 s 0 1.5k\nC2 s tap 1u\nR4 tap 0 10k\n.end\n"
    )
}

#[test]
fn a_reference_held_by_a_small_capacitor_is_a_rail_where_it_turns_below_what_is_heard() {
    // 470 kΩ beside 470 kΩ and 100 nF turn at 6.8 Hz.
    let read = netlist(&referenced("470k", "100n"), &said("drive", "tap"));
    has(
        &read.notes,
        "bias is taken as a rail of the supply: fed from a supply through a resistor or a \
         choke, and held by a capacitor to the ground (a capacitor of 1 µF or more, or a \
         smaller one that turns with what feeds the net below 20 Hz: the rule is ours)",
    );
    assert_eq!(class(&made(&read), "bias"), "supply");
    // 10 kΩ beside 10 kΩ and 100 nF turn at 320 Hz: not a rail, and not
    // passed over without a word.
    let read = netlist(&referenced("10k", "100n"), &said("drive", "tap"));
    has(
        &read.notes,
        "bias is fed from a supply through a resistor or a choke and has a capacitor to the \
         ground, and is not taken as a rail: they turn at 320 Hz, which is heard",
    );
    has(&read.notes, "give the net the class supply");
    assert_eq!(class(&made(&read), "bias"), "signal");
    // As large a capacitor as held a net before holds it still.
    let read = netlist(&referenced("10k", "10u"), &said("drive", "tap"));
    assert_eq!(class(&made(&read), "bias"), "supply");
}
