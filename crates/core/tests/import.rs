//! Bringing circuits in from other people's files: the three reference
//! netlists of `fixtures/spice/`, whole; one of ours that holds a thing
//! of each kind the reader takes and a few it does not; and what is no
//! netlist. That what comes in rests where the original rests is held
//! with ngspice, in `crates/server/tests/import.rs`.

use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::circuit::Circuit;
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
         choke, and held by a capacitor to the ground",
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
         through a resistor or a choke, and held by a capacitor to the ground",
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
