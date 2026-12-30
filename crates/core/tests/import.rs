//! Bringing circuits in from other people's files: the three reference
//! netlists of `fixtures/spice/`, whole; one of ours that holds a thing
//! of each kind the reader takes and a few it does not; and what is no
//! netlist. That what comes in rests where the original rests is held
//! with ngspice, in `crates/server/tests/import.rs`.

use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::circuit::Circuit;
use daudio_core::import::kicad::{self, Sheets};
use daudio_core::import::ltspice::{self, Symbols};
use daudio_core::import::{Asked, Read, spice};
use daudio_core::layout::lint;
use daudio_core::models::Library;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn made(read: &Read) -> Circuit {
    let empty = Circuit::from_json("{\"format\": 1, \"name\": \"empty\"}").unwrap();
    empty.changed_by(&read.ops).unwrap().0
}

fn has(lines: &[String], line: &str) {
    assert!(
        lines.iter().any(|one| one == line),
        "no `{line}` in:\n{}",
        lines.join("\n")
    );
}

fn stages(circuit: &Circuit) -> Vec<(String, usize)> {
    circuit
        .stages
        .iter()
        .map(|stage| {
            let parts = circuit
                .components
                .iter()
                .filter(|part| part.stage.as_deref() == Some(&stage.id))
                .count();
            (stage.name.clone(), parts)
        })
        .collect()
}

fn named(names: &[(&str, usize)]) -> Vec<(String, usize)> {
    names
        .iter()
        .map(|(name, parts)| ((*name).to_owned(), *parts))
        .collect()
}

fn reference(name: &str) -> Read {
    let text = fs::read_to_string(fixtures().join(format!("spice/{name}.cir"))).unwrap();
    spice::read(&text, Library::generic(), &Asked::default()).unwrap()
}

fn on(circuit: &Circuit, name: &str) -> Vec<String> {
    let part = circuit
        .components
        .iter()
        .find(|part| part.reference == name)
        .unwrap_or_else(|| panic!("no {name}"));
    let mut pins: Vec<String> = part
        .pins
        .iter()
        .map(|(pin, net)| format!("{pin}={}", net.as_deref().unwrap_or("-")))
        .collect();
    pins.sort();
    pins
}

fn said(circuit: &Circuit, name: &str) -> (String, Option<String>, Option<String>) {
    let part = circuit
        .components
        .iter()
        .find(|part| part.reference == name)
        .unwrap_or_else(|| panic!("no {name}"));
    (part.kind.clone(), part.value.clone(), part.model.clone())
}

/// The overdrive comes in whole: nothing left, nothing to find, drawn,
/// and cut into stages much as a person cut the reference circuit that
/// was made from it by hand.
#[test]
fn the_overdrive_comes_in_whole_and_drawn() {
    let read = reference("overdrive");
    assert_eq!(read.name, "Overdrive pedal");
    assert!(read.left.is_empty() && read.needs.is_empty() && read.models.is_empty());
    has(
        &read.notes,
        "RTONEA and RTONEB are the potentiometer RV2, 20k: the parameter tone moves them \
         against each other, and is its setting, 0.5",
    );
    has(
        &read.notes,
        "RDRIVE is the potentiometer RV1, 500k: the parameter drive moves it from nothing to \
         that, and is its setting, 0.5",
    );
    has(
        &read.notes,
        "vref is taken as a rail of the supply: fed from a supply through a resistor or a \
         choke, and held by a capacitor to the ground (a capacitor of 1 µF or more, or a smaller one that turns with what feeds the net \
         below 20 Hz: the rule is ours)",
    );
    has(&read.notes, "the input is taken to be in, by its name");
    let circuit = made(&read);
    assert_eq!(circuit.problems(), Vec::new());
    assert!(lint(&circuit).is_empty());
    assert!(circuit.components.iter().all(|part| part.at.is_some()));
    assert_eq!(
        stages(&circuit),
        named(&[
            ("About Q1", 6),
            ("About U1a", 10),
            ("About U1b", 8),
            ("About Q2", 10),
            ("Supply", 4)
        ])
    );
    // A name that is one here is kept; the op-amp's halves are sections
    // of one device; what had another name has the next free number.
    assert_eq!(
        said(&circuit, "R4"),
        ("resistor".to_owned(), Some("4.7k".to_owned()), None)
    );
    assert_eq!(
        said(&circuit, "U1a"),
        ("opamp".to_owned(), None, Some("OPAMP_AUDIO".to_owned()))
    );
    assert_eq!(
        on(&circuit, "U1a"),
        ["+=p1", "-=m1", "out=o1", "v+=vcc", "v-=gnd"]
    );
    assert_eq!(said(&circuit, "Q1").0, "npn");
    assert!(read.names.contains(&("RB1".to_owned(), "R14".to_owned())));
    // The tone control: the half that grows with the turn is on pin 1.
    assert_eq!(said(&circuit, "RV2").1.as_deref(), Some("20k"));
    assert_eq!(on(&circuit, "RV2"), ["1=m2", "2=tw", "3=t1"]);
    // The drive is one resistor that goes from nothing: the wiper is
    // tied to the far end.
    assert_eq!(on(&circuit, "RV1"), ["1=d1", "2=o1", "3=o1"]);
    let control = circuit
        .controls
        .iter()
        .find(|control| control.reference == "RV3")
        .unwrap();
    assert_eq!(control.name, "Level");
    assert_eq!(control.setting.to_string(), "0.8");
    let ports: Vec<(&str, &str, &str)> = circuit
        .ports
        .iter()
        .map(|port| (port.name.as_str(), port.kind.as_str(), port.net.as_str()))
        .collect();
    assert_eq!(
        ports,
        [
            ("in", "input", "in"),
            ("out", "output", "out"),
            ("vcc", "supply", "vcc")
        ]
    );
    assert_eq!(circuit.ports[2].voltage.as_deref(), Some("9"));
    // The same file gives the same operations.
    assert_eq!(reference("overdrive"), read);
}

/// A transformer that is nothing like the tube amplifier's: a line
/// transformer of one to one, with windings of other resistances and a
/// looser coupling. What its file says of it is in its value, and the
/// netlist made of the circuit has the file's own figures.
#[test]
fn a_transformer_keeps_the_resistances_and_the_coupling_its_file_gives_it() {
    let text = "* a line transformer\n\
                VIN in 0 AC 1\n\
                RSRC in a 600\n\
                LP a pr 4\n\
                RP pr 0 50\n\
                LS out sr 4\n\
                RS sr 0 60\n\
                K1 LP LS 0.99\n\
                RL out 0 10k\n\
                .end\n";
    let read = spice::read(text, Library::generic(), &Asked::default()).unwrap();
    assert!(read.left.is_empty(), "{:?}", read.left);
    let circuit = made(&read);
    let transformer = circuit
        .components
        .iter()
        .find(|part| part.kind == "transformer")
        .unwrap_or_else(|| panic!("no transformer: {:?}", read.notes));
    let value = transformer.value.as_deref().unwrap();
    for stated in ["4H", "rp=50", "rs=60", "k=0.99"] {
        assert!(
            value.split_whitespace().any(|word| word == stated),
            "no {stated} in {value}"
        );
    }
    // Nothing is said to differ from the file: nothing does.
    assert!(
        !read.notes.iter().any(|note| note.contains("in the file")),
        "{:?}",
        read.notes
    );
    let netlist = daudio_core::netlist::netlist(
        &circuit,
        Library::generic(),
        daudio_core::netlist::Options::default(),
    )
    .unwrap()
    .text;
    for line in [" 4e0\n", " 5e1\n", " 6e1\n", " 9.9e-1\n"] {
        assert!(
            netlist
                .lines()
                .any(|one| format!("{one}\n").ends_with(line)
                    && one.contains(&transformer.reference)),
            "no line of the transformer ending in {line:?}:\n{netlist}"
        );
    }
}

#[test]
fn the_tube_amplifier_comes_in_with_its_transformer_and_its_rails() {
    let read = reference("tube-amp");
    assert!(read.left.is_empty() && read.needs.is_empty());
    has(
        &read.notes,
        "LP1, RP1, LP2, RP2, LS1, RS1, KOT1, KOT2 and KOT3 are the transformer T1, 3.4k:8 32H",
    );
    has(
        &read.notes,
        "bias, bp, lch, pi, pre and sc are taken as rails of the supply: fed from a supply \
         through a resistor or a choke, and held by a capacitor to the ground (a capacitor \
         of 1 µF or more, or a smaller one that turns with what feeds the net below 20 Hz: \
         the rule is ours)",
    );
    let circuit = made(&read);
    assert_eq!(circuit.problems(), Vec::new());
    assert!(lint(&circuit).is_empty());
    assert_eq!(
        stages(&circuit),
        named(&[
            ("About V1a", 9),
            ("About V1b", 7),
            ("About V2a and V2b", 15),
            ("About V3a and V3b", 19),
            ("About V4 and V5", 16),
            ("Supply", 15)
        ])
    );
    // The transformer is the one the reference circuit has, pin for pin.
    let by_hand =
        Circuit::from_json(&fs::read_to_string(fixtures().join("circuits/tube-amp.json")).unwrap())
            .unwrap();
    let theirs = by_hand
        .components
        .iter()
        .find(|part| part.reference == "T1")
        .unwrap();
    let ours = circuit
        .components
        .iter()
        .find(|part| part.reference == "T1")
        .unwrap();
    assert_eq!(ours.pins, theirs.pins);
    assert_eq!(ours.value.as_deref(), Some("3.4k:8 32H"));
    assert_eq!(circuit.controls.len(), 6);
    let supplies: Vec<(&str, Option<&str>)> = circuit
        .ports
        .iter()
        .filter(|port| port.kind == "supply")
        .map(|port| (port.net.as_str(), port.voltage.as_deref()))
        .collect();
    assert_eq!(supplies, [("raw", Some("470")), ("braw", Some("-46"))]);
    assert_eq!(
        said(&circuit, "V4"),
        ("pentode".to_owned(), None, Some("PENTODE_EL34".to_owned()))
    );
}

#[test]
fn the_power_amplifier_comes_in_with_its_output_pairs_as_one_stage() {
    let read = reference("power-amp");
    assert!(read.left.is_empty() && read.needs.is_empty());
    has(&read.notes, "the output is taken to be spk, by its name");
    let circuit = made(&read);
    assert_eq!(circuit.components.len(), 174);
    assert_eq!(circuit.problems(), Vec::new());
    assert!(lint(&circuit).is_empty());
    // The fourteen pairs of output transistors are one stage, not
    // twenty-eight.
    assert_eq!(circuit.stages.len(), 6);
    assert_eq!(
        stages(&circuit)[4],
        ("About Q22, Q23 and 28 more".to_owned(), 67)
    );
}

/// One of each thing the reader takes, and a few it does not.
#[test]
fn what_is_taken_is_said_and_what_is_not_is_said_with_its_line() {
    let text = fs::read_to_string(fixtures().join("import/mixed.cir")).unwrap();
    let read = spice::read(&text, Library::generic(), &Asked::default()).unwrap();
    assert_eq!(read.name, "A small amplifier, to try the reader");
    assert_eq!(
        read.left,
        [
            "line 5: `.include \"models/vendor.lib\"` is not followed: one file is read, and a \
             model it only names is looked for in the library",
            "XS (line 29) uses the subcircuit squarer, which holds what a circuit here has no \
             part for; if it is a model of a device, say of which kind (squarer=opamp), and it \
             is taken as one",
            "E1 (line 30) is a controlled source, which a circuit here has no part for: it is \
             left out",
            "the coupling of L1 and L2 is not taken, and they are left as inductors: a \
             transformer here is windings that are each coupled to every other, and closely \
             (0.95 at least)",
            "Q2 (line 31) names the model BC999, which is neither in the file nor in the \
             library, and nothing says what kind of component that is a model of: it is left \
             out; say the kind (BC999=npn)",
        ]
    );
    assert_eq!(
        read.needs,
        [
            "1N4148 is named and is neither in the file nor in the library: find its model and \
             bring it in",
            "BC999 is named and is neither in the file nor in the library: find its model and \
             bring it in",
        ]
    );
    has(
        &read.notes,
        "VSIG drives src: that is the input, and its signal (SIN) is not taken: the signal is \
         said with an analysis",
    );
    has(
        &read.notes,
        "R9's value, `rload`, is taken as 10k with the file's parameters",
    );
    has(
        &read.notes,
        "2 lines of analyses, options and what to print are not taken: a circuit here is its \
         parts, and its analyses are said beside it",
    );
    // The models the file defines and the circuit uses are for the
    // library, with all the file's definitions as they were written.
    let models: Vec<(&str, &str)> = read
        .models
        .iter()
        .map(|model| (model.name.as_str(), model.kind.as_str()))
        .collect();
    assert_eq!(models, [("QX", "npn"), ("DX", "diode")]);
    assert!(
        read.definitions
            .starts_with(".model DX D(IS=2.5n N=1.8 RS=0.6)\n.model QX NPN(")
    );
    assert!(
        read.definitions
            .contains(".subckt squarer a b\nB1 b 0 V=V(a)*V(a)\n.ends\n")
    );

    let circuit = made(&read);
    // A subcircuit of plain parts is opened where it is used, with what
    // it is given: 10k in 0.8 and 0.2.
    assert_eq!(said(&circuit, "R11").1.as_deref(), Some("8k"));
    assert_eq!(on(&circuit, "R11"), ["1=vcc", "2=b"]);
    assert_eq!(said(&circuit, "R12").1.as_deref(), Some("2k"));
    assert_eq!(on(&circuit, "R12"), ["1=b", "2=gnd"]);
    assert!(
        read.names
            .contains(&("XD1.R1".to_owned(), "R11".to_owned()))
    );
    // A transistor with its substrate named, of a model the file defines.
    assert_eq!(
        said(&circuit, "Q1"),
        ("npn".to_owned(), None, Some("QX".to_owned()))
    );
    assert_eq!(on(&circuit, "Q1"), ["b=b", "c=c", "e=e"]);
    // SPICE's Meg, and a unit after the number.
    assert_eq!(said(&circuit, "R14").1.as_deref(), Some("1M"));
    assert_eq!(said(&circuit, "C2").1.as_deref(), Some("10u"));
    // A diode is taken as one though its model is still to be found.
    assert_eq!(
        said(&circuit, "D2"),
        ("diode".to_owned(), None, Some("1N4148".to_owned()))
    );
    assert_eq!(said(&circuit, "IS1").1.as_deref(), Some("1m"));
    // One resistor that a parameter moves is a potentiometer.
    assert_eq!(on(&circuit, "RV1"), ["1=e", "2=gx", "3=gx"]);
    // A source the other way up is a negative supply.
    let supplies: Vec<(&str, Option<&str>)> = circuit
        .ports
        .iter()
        .filter(|port| port.kind == "supply")
        .map(|port| (port.net.as_str(), port.voltage.as_deref()))
        .collect();
    assert_eq!(supplies, [("vcc", Some("12")), ("vee", Some("-12"))]);
    assert_eq!(circuit.ports[0].net, "src");
    // What follows `.end` is not read.
    assert!(!circuit.nets.iter().any(|net| net.name == "never"));
    // What was left out leaves the circuit unfinished, and the check says
    // where.
    let problems: Vec<String> = circuit.problems().iter().map(ToString::to_string).collect();
    assert!(
        problems
            .iter()
            .any(|problem| problem.starts_with("nets.tap: only L1.2 is on it")),
        "{problems:?}"
    );

    // Said what they are, the rest comes in.
    let asked = Asked {
        kinds: [("BC999".to_owned(), "npn".to_owned())].into(),
        output: Some("C".to_owned()),
        name: Some("Tried".to_owned()),
        ..Asked::default()
    };
    let read = spice::read(&text, Library::generic(), &asked).unwrap();
    assert_eq!(read.name, "Tried");
    assert!(!read.left.iter().any(|left| left.starts_with("Q2 ")));
    let circuit = made(&read);
    assert_eq!(
        said(&circuit, "Q2"),
        ("npn".to_owned(), None, Some("BC999".to_owned()))
    );
    assert!(
        circuit
            .ports
            .iter()
            .any(|port| port.kind == "output" && port.net == "c")
    );
    has(
        &read.needs,
        "BC999 is named and is neither in the file nor in the library: find its model and \
         bring it in",
    );
}

#[test]
fn what_is_no_netlist_is_refused_with_its_reason() {
    let read = |text: &str, asked: &Asked| {
        spice::read(text, Library::generic(), asked).map(|read| read.name)
    };
    let none = Asked::default();
    assert_eq!(
        read("only a title\n", &none).unwrap_err(),
        "there is no element in this that can be taken: a netlist has a line for each part, as \
         `R1 in out 10k`"
    );
    assert_eq!(
        read("floating\nR1 a b 1k\nR2 b a 1k\n", &none).unwrap_err(),
        "nothing in this is on node 0: a netlist measures every voltage from it, and so does a \
         circuit here from its ground"
    );
    assert_eq!(
        read("open\n.subckt half a b\nR1 a b 1k\nR1 x 0 1k\n", &none).unwrap_err(),
        "the subcircuit half is not closed: there is no `.ends` after it"
    );
    let wrong = Asked {
        kinds: [("X".to_owned(), "resistor".to_owned())].into(),
        ..Asked::default()
    };
    assert!(read("t\nR1 a 0 1k\n", &wrong).unwrap_err().starts_with(
        "`resistor` is not a kind of component that has a model, so X cannot be a model of one"
    ));
    let nowhere = Asked {
        input: Some("vin".to_owned()),
        ..Asked::default()
    };
    assert_eq!(
        read("t\nR1 a 0 1k\nR2 a 0 1k\n", &nowhere).unwrap_err(),
        "there is no node `vin` in the file for the input to be on"
    );
    assert_eq!(
        read("t\nR1 a 0 1k\0\n", &none).unwrap_err(),
        "this is not text: a netlist is"
    );
    // A file with no title: the first line is a command, and is read.
    assert_eq!(
        read(
            ".param r=1k\nR1 in 0 {r}\nR2 in out 1k\nR3 out 0 1k\n",
            &none
        )
        .unwrap(),
        "Imported circuit"
    );
}

// LTspice schematics: three of ours in `fixtures/import/ltspice/`, each
// with the netlist it stands for beside it.

fn sample(name: &str) -> String {
    fs::read_to_string(fixtures().join("import/ltspice").join(name)).unwrap()
}

fn drawn(text: &str, given: &Symbols, asked: &Asked) -> Read {
    ltspice::read(text, given, Library::generic(), asked).unwrap()
}

fn net(circuit: &Circuit, reference: &str, pin: &str) -> String {
    circuit
        .components
        .iter()
        .find(|part| part.reference == reference)
        .unwrap_or_else(|| panic!("no {reference}"))
        .pins[pin]
        .clone()
        .unwrap()
}

fn place(circuit: &Circuit, reference: &str) -> ([i32; 2], u16, bool) {
    let part = circuit
        .components
        .iter()
        .find(|part| part.reference == reference)
        .unwrap_or_else(|| panic!("no {reference}"));
    (part.at.unwrap(), part.rot, part.mirror)
}

fn op_names(read: &Read) -> Vec<String> {
    read.ops
        .iter()
        .map(|op| {
            serde_json::to_value(op).unwrap()["op"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

#[test]
fn a_schematic_comes_in_with_its_parts_where_the_file_has_them() {
    let read = drawn(
        &sample("booster.asc"),
        &Symbols::default(),
        &Asked::default(),
    );
    assert_eq!(read.left, Vec::<String>::new());
    assert_eq!(read.needs, Vec::<String>::new());
    has(
        &read.notes,
        "Vin drives in: that is the input, and its signal (SINE) is not taken: the signal is \
         said with an analysis",
    );
    has(&read.notes, "the output is taken to be out, by its name");
    let circuit = made(&read);
    assert_eq!(circuit.components.len(), 9);
    assert_eq!(circuit.problems(), Vec::new());
    assert_eq!(lint(&circuit), Vec::new());
    assert!(
        circuit
            .description
            .ends_with("Read from an LTspice schematic."),
        "{}",
        circuit.description
    );

    // What is joined: by a wire, by a flag on a pin, by a flag on a wire.
    for (reference, pin, on) in [
        ("Q1", "c", "c"),
        ("Q1", "b", "b"),
        ("Q1", "e", "e"),
        ("R3", "1", "vcc"),
        ("R3", "2", "c"),
        ("R4", "1", "e"),
        ("R4", "2", "gnd"),
        ("C3", "1", "e"),
        ("R1", "2", "b"),
        ("R2", "1", "b"),
        ("C1", "1", "b"),
        ("C1", "2", "in"),
        ("C2", "1", "out"),
        ("C2", "2", "c"),
        ("R5", "1", "out"),
    ] {
        assert_eq!(net(&circuit, reference, pin), on, "{reference}.{pin}");
    }
    assert_eq!(
        circuit
            .components
            .iter()
            .find(|c| c.reference == "C3")
            .unwrap()
            .value
            .as_deref(),
        Some("22u"),
        "a micro sign is the u it stands for"
    );

    // Where: eight of LTspice's units to one of the grid. The transistor
    // has its collector at 256,144, its base at 192,192 and its emitter
    // at 256,240: the middle of the three is 29.3,24, and ours has the
    // middle of its pins at its own place. R3 stands from 256,48 down to
    // 256,128, its first pin up; C1 lies from 96,192 back to 32,192.
    assert_eq!(place(&circuit, "Q1"), ([29, 24], 0, false));
    assert_eq!(place(&circuit, "R3"), ([32, 11], 270, false));
    assert_eq!(place(&circuit, "C1"), ([8, 24], 180, false));
    // The supply is where its source was, the input and the output
    // beside the drawing.
    let port = |name: &str| {
        circuit
            .ports
            .iter()
            .find(|port| port.name == name)
            .unwrap()
            .at
            .unwrap()
    };
    assert_eq!(port("vcc"), [-24, 6]);
    let xs: Vec<i32> = circuit
        .components
        .iter()
        .map(|c| c.at.unwrap()[0])
        .collect();
    assert!(port("in")[0] < *xs.iter().min().unwrap().min(&-24));
    assert!(port("out")[0] > *xs.iter().max().unwrap());
    assert_eq!(port("in")[1], 26, "as high as the source's pin, at 208");
    assert_eq!(port("out")[1], 18, "as high as the net, at 144");

    // No stage is cut and nothing is laid out: the wires are drawn again.
    let ops = op_names(&read);
    assert_eq!(ops.last().map(String::as_str), Some("route"));
    assert!(!ops.iter().any(|op| op == "tidy" || op == "add_stage"));
    assert!(circuit.stages.is_empty());
    for name in ["b", "c", "e"] {
        let net = circuit.nets.iter().find(|net| net.name == name).unwrap();
        assert!(!net.wires.is_empty(), "{name} is not drawn");
    }
}

#[test]
fn a_schematic_is_read_as_the_netlist_it_stands_for() {
    let read = drawn(
        &sample("clipper.asc"),
        &Symbols::default(),
        &Asked::default(),
    );
    assert_eq!(read.left, Vec::<String>::new());
    assert_eq!(read.needs, Vec::<String>::new());
    has(
        &read.notes,
        "Rvol_a and Rvol_b are the potentiometer RV1, 100k: the parameter vol moves them \
         against each other, and is its setting, 0.5",
    );
    let circuit = made(&read);
    assert_eq!(circuit.components.len(), 14);
    assert_eq!(circuit.problems(), Vec::new());
    assert_eq!(lint(&circuit), Vec::new());
    let part = |reference: &str| {
        circuit
            .components
            .iter()
            .find(|c| c.reference == reference)
            .unwrap()
    };
    // The symbol's pins in the netlist's order are the model's.
    assert_eq!(part("U1").kind, "opamp");
    assert_eq!(part("U1").model.as_deref(), Some("OPAMP_AUDIO"));
    for (pin, on) in [
        ("+", "p"),
        ("-", "n"),
        ("v+", "vp"),
        ("v-", "vn"),
        ("out", "o"),
    ] {
        assert_eq!(net(&circuit, "U1", pin), on, "U1.{pin}");
    }
    // Turned and mirrored symbols, and a pin that lies on another's.
    for (reference, pin, on) in [
        ("R3", "1", "o"),
        ("R3", "2", "n"),
        ("R4", "1", "n"),
        ("R4", "2", "m"),
        ("C2", "1", "m"),
        ("D1", "a", "d"),
        ("D1", "k", "gnd"),
        ("D2", "a", "gnd"),
        ("D2", "k", "d"),
        ("RV1", "1", "gnd"),
        ("RV1", "2", "out"),
        ("RV1", "3", "o2"),
        ("R2", "2", "ref"),
    ] {
        assert_eq!(net(&circuit, reference, pin), on, "{reference}.{pin}");
    }
    assert_eq!(part("R4").value.as_deref(), Some("4.7k"), "4k7");
    assert_eq!(part("R1").value.as_deref(), Some("1M"), "1Meg");
    // The two supplies: one with its positive end on the ground.
    let volts: Vec<(&str, Option<&str>)> = circuit
        .ports
        .iter()
        .filter(|port| port.kind == "supply")
        .map(|port| (port.name.as_str(), port.voltage.as_deref()))
        .collect();
    assert_eq!(volts, [("vp", Some("12")), ("vn", Some("-5"))]);
    // The diodes stand, one up and one down.
    assert_eq!(place(&circuit, "D1").1, 270);
    assert_eq!(place(&circuit, "D2").1, 90);
}

#[test]
fn what_a_schematic_holds_that_is_not_taken_is_said() {
    let text = sample("leftovers.asc");
    let read = drawn(&text, &Symbols::default(), &Asked::default());
    assert_eq!(
        read.left,
        [
            "U9 is drawn with the symbol Pedals\\fuzz, whose pins are not known here: give \
             its symbol file, fuzz.asy; it is left out",
            "the text at 0,240: `.include models.lib` is not followed: one file is read, and \
             a model it only names is looked for in the library",
            "the text at 0,272: `.lib opamp.sub` is not followed: one file is read, and a \
             model it only names is looked for in the library",
            "B1 (at 256,0) is a behavioural source, which a circuit here has no part for: it \
             is left out",
        ]
    );
    has(
        &read.notes,
        "what LTspice lets be said of a part beside its value is not taken, a series \
         resistance among it: C1 (Rser=0.05)",
    );
    let circuit = made(&read);
    assert_eq!(circuit.components.len(), 4);
    assert_eq!(circuit.problems(), Vec::new());
    assert_eq!(lint(&circuit), Vec::new());

    // With its symbol's file the box is read, and what is then missing is
    // what its model is a model of.
    let mut given = Symbols::default();
    given.add("fuzz", &sample("fuzz.asy")).unwrap();
    let read = drawn(&text, &given, &Asked::default());
    assert!(
        !read
            .left
            .iter()
            .any(|line| line.contains("whose pins are not known"))
    );
    assert!(
        read.left.iter().any(|line| line.starts_with(
            "XU9 (at 400,0) names the model FUZZ, which is neither in the file nor in the \
             library, and nothing says what kind of component that is a model of"
        )),
        "{:?}",
        read.left
    );
}

#[test]
fn a_pin_on_a_wire_is_joined_and_wires_that_only_cross_are_not() {
    // R2's upper pin, at 112,16, lies on the wire from R1 to the flag a.
    // The wire down to R3 crosses that wire at 64,16 and ends nowhere on
    // it.
    let text = "Version 4\nSHEET 1 880 680\nWIRE 16 16 208 16\nWIRE 64 -32 64 64\n\
        WIRE 64 64 64 80\nFLAG 16 96 0\nFLAG 112 96 0\nFLAG 64 160 0\nFLAG 208 16 a\n\
        FLAG 64 -32 x\nSYMBOL res 0 0 R0\nSYMATTR InstName R1\nSYMATTR Value 1k\n\
        SYMBOL res 96 0 R0\nSYMATTR InstName R2\nSYMATTR Value 1k\nSYMBOL res 48 64 R0\n\
        SYMATTR InstName R3\nSYMATTR Value 1k\n";
    let asked = Asked {
        input: Some("a".to_owned()),
        output: Some("x".to_owned()),
        ..Asked::default()
    };
    let circuit = made(&drawn(text, &Symbols::default(), &asked));
    assert_eq!(net(&circuit, "R1", "1"), "a");
    assert_eq!(net(&circuit, "R2", "1"), "a");
    assert_eq!(net(&circuit, "R3", "1"), "x");
    assert_eq!(net(&circuit, "R3", "2"), "gnd");
}

#[test]
fn a_symbol_says_what_its_model_is_a_model_of_and_a_device_with_none_is_said() {
    // A p-channel transistor by its symbol, with a model that is nowhere;
    // and a transistor for which the file chooses none.
    let text = "Version 4\nSHEET 1 880 680\nFLAG 48 0 out\nFLAG 0 80 in\nFLAG 48 96 0\n\
        FLAG 240 0 out\nFLAG 176 48 in\nFLAG 240 96 0\nSYMBOL pmos 0 0 R0\n\
        SYMATTR InstName M1\nSYMATTR Value IRF9540\nSYMBOL npn 176 0 R0\n\
        SYMATTR InstName Q1\n";
    let read = drawn(text, &Symbols::default(), &Asked::default());
    assert_eq!(read.left, Vec::<String>::new());
    has(
        &read.notes,
        "Q1 has no model chosen in the file, where LTspice takes a device of its own: choose \
         one",
    );
    assert_eq!(
        read.needs,
        [
            "IRF9540 is named and is neither in the file nor in the library: find its model \
             and bring it in",
            "NPN is named and is neither in the file nor in the library: find its model and \
             bring it in",
        ]
    );
    let circuit = made(&read);
    let m1 = circuit
        .components
        .iter()
        .find(|c| c.reference == "M1" || c.model.as_deref() == Some("IRF9540"))
        .unwrap();
    assert_eq!(m1.kind, "mosfet_p");
}

#[test]
fn what_is_no_schematic_is_refused() {
    let read = |text: &str| {
        ltspice::read(
            text,
            &Symbols::default(),
            Library::generic(),
            &Asked::default(),
        )
        .unwrap_err()
    };
    assert_eq!(
        read("* a netlist\nR1 a 0 1k\n"),
        "this does not begin as an LTspice schematic does, with its `Version` line"
    );
    assert_eq!(
        read("Version 4\nSHEET 1 880 680\nSHEET 2 880 680\n"),
        "the file has more than one sheet, and one sheet is read"
    );
    assert_eq!(
        read("Version 4\nSHEET 1 880 680\nSYMBOL res 0 0 R45\nSYMATTR InstName R1\n"),
        "the symbol at 0,0 is turned `R45`, which is no way a symbol is turned"
    );
    assert_eq!(
        read("Version 4\nSHEET 1 880 680\nWIRE 0 0 16\n"),
        "line 3 is not whole: `WIRE 0 0 16`"
    );
    assert_eq!(
        read("Version 4\nSHEET 1 880 680\nSYMBOL Mine\\\\box 0 0 R0\nSYMATTR InstName U1\n"),
        "nothing in this schematic can be taken: it has no symbol whose pins are known here \
         (U1 is drawn with the symbol Mine\\box, whose pins are not known here: give its \
         symbol file, box.asy; it is left out)"
    );
    assert_eq!(read("Version 4\0"), "this is not text: a schematic is");
}

// KiCad schematics: two of ours in `fixtures/import/kicad/`, each with
// the netlist it stands for beside it.

fn kicad_sample(name: &str) -> String {
    fs::read_to_string(fixtures().join("import/kicad").join(name)).unwrap()
}

fn preamp(asked: &Asked) -> (Read, Vec<kicad::Ordered>) {
    let root = kicad_sample("preamp.kicad_sch");
    assert_eq!(kicad::sheets_of(&root).unwrap(), ["preamp-gain.kicad_sch"]);
    let mut sheets = Sheets::default();
    sheets.add(
        "preamp-gain.kicad_sch",
        kicad_sample("preamp-gain.kicad_sch"),
    );
    kicad::read(&root, "preamp", &sheets, Library::generic(), asked).unwrap()
}

#[test]
fn a_kicad_schematic_comes_in_by_its_symbols_pins_and_its_labels() {
    let text = kicad_sample("booster.kicad_sch");
    let (read, ordered) = kicad::read(
        &text,
        "booster",
        &Sheets::default(),
        Library::generic(),
        &Asked::default(),
    )
    .unwrap();
    let circuit = made(&read);
    assert_eq!(circuit.problems(), Vec::new());
    assert!(lint(&circuit).is_empty(), "{:?}", lint(&circuit));
    assert_eq!(circuit.components.len(), 9);
    // The transistor by its pins' names, wherever its symbol's numbers
    // put them; its model is its value, which the library has.
    assert_eq!(
        said(&circuit, "Q1"),
        ("npn".to_owned(), None, Some("QN_SMALL".to_owned()))
    );
    assert_eq!(net(&circuit, "Q1", "c"), "c");
    assert_eq!(net(&circuit, "Q1", "b"), "b");
    assert_eq!(net(&circuit, "Q1", "e"), "e");
    // A value however it was typed.
    for (reference, value) in [("R3", "10k"), ("C3", "22u"), ("C1", "100n"), ("C2", "1u")] {
        assert_eq!(said(&circuit, reference).1.as_deref(), Some(value));
    }
    // A power symbol is a net everywhere: the ground, and a supply of
    // the voltage its name says.
    assert_eq!(net(&circuit, "R4", "2"), "gnd");
    assert_eq!(net(&circuit, "R2", "1"), "gnd");
    assert_eq!(net(&circuit, "R3", "1"), "+9v");
    assert_eq!(net(&circuit, "R1", "1"), "+9v");
    has(
        &read.notes,
        "+9v (9 V) is taken as a supply by its power symbol in the file: a schematic has no \
         source for it, and the voltage is the one its name says",
    );
    // A wire's end in the middle of another, and a pin on a wire.
    assert_eq!(net(&circuit, "C3", "1"), "e");
    assert_eq!(net(&circuit, "C1", "2"), "b");
    assert_eq!(net(&circuit, "R2", "2"), "b");
    // A label joins what no wire does.
    assert_eq!(net(&circuit, "R5", "1"), "out");
    has(&read.notes, "the input is taken to be in, by its name");
    has(&read.notes, "the output is taken to be out, by its name");
    // What is no kind of part here is said, with where it was.
    assert_eq!(
        read.left,
        ["CONN_01X02 (is not a kind of part that is known here): J1 on gnd and out is left out"]
    );
    // A part named by its maker's number is for the catalogue.
    assert_eq!(
        ordered,
        [kicad::Ordered {
            reference: "R3".to_owned(),
            kind: "resistor".to_owned(),
            manufacturer: "Acme Resistor".to_owned(),
            number: "AR-025-10K".to_owned(),
            datasheet: String::new(),
        }]
    );
    // The parts are where the file has them: the transistor between its
    // divider and its load, the emitter's parts below it.
    let at = |reference: &str| place(&circuit, reference).0;
    assert!(at("R1")[0] < at("Q1")[0] && at("Q1")[0] < at("R5")[0]);
    assert!(at("R3")[1] < at("Q1")[1] && at("Q1")[1] < at("R4")[1]);
    assert!(at("C1")[0] < at("R1")[0]);
    assert_eq!(stages(&circuit), named(&[]));
    assert_eq!(op_names(&read).last().map(String::as_str), Some("route"));
}

#[test]
fn the_sheets_of_a_kicad_schematic_are_joined_through_their_pins_and_are_stages() {
    let (read, ordered) = preamp(&Asked::default());
    let circuit = made(&read);
    assert_eq!(circuit.problems(), Vec::new());
    assert!(lint(&circuit).is_empty(), "{:?}", lint(&circuit));
    assert_eq!(ordered, []);
    assert_eq!(stages(&circuit), named(&[("preamp", 6), ("gain", 7)]));
    // A symbol of several units is a part for each section, with the
    // supply pins of its own unit on every one.
    for section in ["U1a", "U1b"] {
        assert_eq!(
            said(&circuit, section),
            ("opamp".to_owned(), None, Some("OPAMP_AUDIO".to_owned()))
        );
        assert_eq!(net(&circuit, section, "v+"), "+9v");
        assert_eq!(net(&circuit, section, "v-"), "gnd");
    }
    // Through the sheet's pins: the capacitor on the first sheet to the
    // amplifier on the second, and back.
    assert_eq!(net(&circuit, "C2", "2"), net(&circuit, "U1a", "+"));
    assert_eq!(net(&circuit, "C3", "1"), net(&circuit, "U1b", "out"));
    assert_eq!(net(&circuit, "U1b", "-"), net(&circuit, "U1b", "out"));
    assert_eq!(net(&circuit, "R4", "2"), "vref");
    assert_eq!(net(&circuit, "R1", "2"), "vref");
    // Two nets of one name on two sheets are two nets, and the first
    // sheet's keeps the name.
    assert_eq!(net(&circuit, "C2", "1"), "in");
    assert_eq!(net(&circuit, "C2", "2"), "in_2");
    assert_eq!(net(&circuit, "R3", "1"), "out");
    // The potentiometer by its numbers, and a control.
    assert_eq!(said(&circuit, "RV1").0, "potentiometer");
    assert_eq!(net(&circuit, "RV1", "1"), "o");
    assert_eq!(net(&circuit, "RV1", "2"), "w");
    assert_eq!(net(&circuit, "RV1", "3"), "gnd");
    assert_eq!(circuit.controls.len(), 1);
    has(
        &read.notes,
        "RV1 is a control, a potentiometer at its middle and a switch off, called by what its \
         value says beside the figure or else by its reference",
    );
    assert_eq!(said(&circuit, "R4").1.as_deref(), Some("1M"));
    assert_eq!(said(&circuit, "R6").1.as_deref(), Some("4.7k"));
    // The second sheet is beside the first.
    let at = |reference: &str| place(&circuit, reference).0;
    assert!(at("R3")[0] < at("R4")[0]);
    assert_eq!(read.left, Vec::<String>::new());
}

#[test]
fn what_a_kicad_schematic_does_not_settle_is_said_and_never_guessed() {
    // A sheet that was not given.
    let root = kicad_sample("preamp.kicad_sch");
    let (read, _) = kicad::read(
        &root,
        "preamp",
        &Sheets::default(),
        Library::generic(),
        &Asked::default(),
    )
    .unwrap();
    has(
        &read.left,
        "the sheet gain is the file preamp-gain.kicad_sch, which was not given: what is on it \
         is left out",
    );
    // A transistor whose symbol says nothing of its polarity, a model
    // the library has not, a rail with no voltage in its name, a symbol
    // with no number.
    let text = kicad_sample("booster.kicad_sch")
        .replace("transistor NPN", "transistor")
        .replace("Q_NPN_BCE", "Q_BCE")
        .replace("QN_SMALL", "BC999")
        .replace("+9V", "VCC")
        .replace("\"R5\"", "\"R?\"");
    let read_with = |asked: &Asked| {
        kicad::read(
            &text,
            "booster",
            &Sheets::default(),
            Library::generic(),
            asked,
        )
        .unwrap()
        .0
    };
    let read = read_with(&Asked::default());
    has(
        &read.left,
        "Q_BCE (is a transistor, and nothing says which way it conducts: say the kind \
         (BC999=npn)): Q1 on b, c and e is left out",
    );
    has(
        &read.left,
        "VCC has a power symbol and no voltage in its name: it is a rail here; give it a supply \
         port with the voltage it has, unless the circuit feeds it itself",
    );
    has(
        &read.left,
        "1 symbol has no number in the file (`R?`): each is given the next free one; annotate \
         the schematic to have them as it would number them",
    );
    let asked = Asked {
        kinds: [("BC999".to_owned(), "pnp".to_owned())].into(),
        ..Asked::default()
    };
    let read = read_with(&asked);
    let circuit = made(&read);
    assert_eq!(said(&circuit, "Q1").0, "pnp");
    // The resistor with no number has the next free one: R5 is not there.
    assert_eq!(said(&circuit, "R5").1.as_deref(), Some("100k"));
    assert_eq!(
        read.needs,
        ["BC999 is named and is not in the library: find its model and bring it in"]
    );
    // What is asked for and is not there.
    let wrong = Asked {
        input: Some("nowhere".to_owned()),
        ..Asked::default()
    };
    assert_eq!(
        kicad::read(
            &text,
            "booster",
            &Sheets::default(),
            Library::generic(),
            &wrong
        )
        .unwrap_err(),
        "the input is said to be nowhere, and no net is called that"
    );
}

#[test]
fn what_is_no_kicad_schematic_is_refused() {
    let read = |text: &str| {
        kicad::read(
            text,
            "it",
            &Sheets::default(),
            Library::generic(),
            &Asked::default(),
        )
        .unwrap_err()
    };
    assert_eq!(
        read("(kicad_pcb (version 1))"),
        "it does not begin as a KiCad schematic does, with `(kicad_sch`: it is a board"
    );
    assert_eq!(
        read("Version 4\nSHEET 1 880 680\n"),
        "it is not a KiCad schematic: the file does not start with a bracket"
    );
    assert!(
        read("(kicad_sch (version 1) (lib_symbols))").starts_with(
            "nothing in this schematic can be taken: it has no symbol of a kind of part"
        ),
    );
    // A sheet inside itself.
    let root = kicad_sample("preamp.kicad_sch");
    let mut sheets = Sheets::default();
    sheets.add("preamp-gain.kicad_sch", root.clone());
    assert_eq!(
        kicad::read(
            &root,
            "preamp",
            &sheets,
            Library::generic(),
            &Asked::default()
        )
        .unwrap_err(),
        "the sheet preamp-gain.kicad_sch is inside itself, or sheets are more than 6 deep"
    );
}
