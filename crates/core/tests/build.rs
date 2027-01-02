//! A production plan (`docs/build.md`), for the overdrive with its
//! board and its box.

use std::fs;
use std::path::PathBuf;

use daudio_core::board::{Board, BoardOp};
use daudio_core::bom::{Kept, derive as bill};
use daudio_core::build::{
    BuildOp, Choices, HEADINGS, Inputs, Plan, ROUND, Reading, SLACK, Tests, Unit, batch_bill,
    derive, spares,
};
use daudio_core::circuit::Circuit;
use daudio_core::enclosure::Enclosure;
use daudio_core::parts::{self, Part};
use daudio_core::results::OperatingPoint;
use daudio_core::scene::PAPER;
use std::collections::{BTreeMap, BTreeSet};

fn fixture(path: &str) -> String {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(path);
    fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}

struct Overdrive {
    circuit: Circuit,
    catalogue: Vec<Part>,
    board: Board,
    enclosure: Enclosure,
}

fn overdrive() -> Overdrive {
    Overdrive {
        circuit: Circuit::from_json(&fixture("circuits/overdrive.json")).unwrap(),
        catalogue: parts::seed(),
        board: Board::from_json(&fixture("boards/placed/overdrive-125B-routed.json")).unwrap(),
        enclosure: Enclosure::from_json(&fixture("enclosures/overdrive-125B.json")).unwrap(),
    }
}

const NO_REGION: &str = "no region is set: say where it is built with `daudio bom region`";

/// The plan of the overdrive with its board and its box, with nothing
/// bought and, unless a run is given, nothing run.
fn plan_with(
    made: &Overdrive,
    choices: &Choices,
    point: Option<&OperatingPoint>,
    supplies: &[(String, f64, f64)],
) -> Plan {
    let bom = bill(&made.circuit, &made.catalogue, &Kept::default(), None);
    derive(&Inputs {
        name: "overdrive",
        circuit: &made.circuit,
        catalogue: &made.catalogue,
        board: Some(&made.board),
        enclosure: Some(&made.enclosure),
        bom: &bom,
        buying: Err(NO_REGION),
        point,
        supplies,
        heat: None,
        targets: 0,
        verdicts: None,
        refs: &[],
        choices,
        of: "abc",
    })
}

fn plan() -> Plan {
    plan_with(&overdrive(), &Choices::default(), None, &[])
}

fn gate<'a>(plan: &'a Plan, name: &str) -> &'a daudio_core::build::Gate {
    plan.gates
        .iter()
        .find(|gate| gate.name == name)
        .unwrap_or_else(|| panic!("no gate {name}"))
}

#[test]
fn each_gate_is_said_with_the_command_that_shows_it_and_a_failing_one_holds_the_plan() {
    let plan = plan();
    assert_eq!(
        plan.gates
            .iter()
            .map(|gate| gate.name.as_str())
            .collect::<Vec<_>>(),
        [
            "circuit",
            "targets",
            "board",
            "footprints",
            "enclosure",
            "heat",
            "bill",
            "offers",
            "sources"
        ]
    );
    for one in &plan.gates {
        assert!(
            matches!(one.state.as_str(), "pass" | "fail" | "unknown"),
            "{one:?}"
        );
        assert!(one.command.starts_with("daudio "), "{one:?}");
        assert!(!one.said.is_empty(), "{one:?}");
    }
    // The reference circuit, its routed board and its box are sound.
    for name in ["circuit", "board", "footprints", "enclosure", "sources"] {
        assert_eq!(gate(&plan, name).state, "pass", "{:?}", gate(&plan, name));
    }
    // Nothing was run and no target set: not known, which is not a pass.
    assert_eq!(gate(&plan, "targets").state, "unknown");
    assert_eq!(gate(&plan, "heat").state, "unknown");
    // No line of the seed's is a real part confirmed on a page, and
    // nobody said where it is built.
    let bill = gate(&plan, "bill");
    assert_eq!(bill.state, "fail");
    assert!(bill.said.contains("still only needs"), "{bill:?}");
    assert_eq!(bill.command, "daudio bom");
    assert_eq!(gate(&plan, "offers").said, NO_REGION);
    assert!(!plan.ready);
    let text = plan.text();
    assert!(
        text.contains("Not ready: 4 of 9 gates do not pass. Nothing should be ordered yet."),
        "{text}"
    );

    // A gate made to fail: a resistor's leg is taken off its net, and
    // the circuit's gate says so, by the command that shows it.
    let mut broken = overdrive();
    let r1 = broken
        .circuit
        .components
        .iter_mut()
        .find(|component| component.reference == "R1")
        .unwrap();
    let pin = r1.pins.keys().next().unwrap().clone();
    r1.pins.remove(&pin);
    assert!(!broken.circuit.problems().is_empty());
    let plan = plan_with(&broken, &Choices::default(), None, &[]);
    let circuit = gate(&plan, "circuit");
    assert_eq!(circuit.state, "fail", "{circuit:?}");
    assert_eq!(circuit.command, "daudio circuit check");
    assert!(circuit.said.contains("in the circuit"), "{circuit:?}");
    assert!(!plan.ready);
}

#[test]
fn every_part_of_the_circuit_is_in_one_step_of_the_assembly_and_in_one_only() {
    let made = overdrive();
    let plan = plan_with(&made, &Choices::default(), None, &[]);
    let mut seen: Vec<&str> = plan
        .assembly
        .iter()
        .flat_map(|step| step.parts.iter().map(|part| part.reference.as_str()))
        .collect();
    let all = seen.len();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), all, "a part is in two steps");
    // The circuit's devices: a part in two sections is one thing to
    // solder.
    let devices: BTreeSet<&str> = made
        .circuit
        .components
        .iter()
        .map(|component| {
            daudio_core::circuit::split_reference(&component.reference)
                .map_or(component.reference.as_str(), |(device, _)| device)
        })
        .collect();
    assert_eq!(seen.into_iter().collect::<BTreeSet<_>>(), devices);
    for step in &plan.assembly {
        // A step of parts on the board has the board's picture and says
        // where each is.
        assert_eq!(step.picture, !step.parts.is_empty(), "{}", step.title);
        for part in &step.parts {
            assert!(
                part.at.ends_with(" mm") || part.at.contains(" mm, on the back"),
                "{part:?}"
            );
            assert!(!part.what.is_empty(), "{part:?}");
        }
    }
    // The lowest first: resistors before capacitors before the controls,
    // and the box after the board.
    let titles: Vec<&str> = plan
        .assembly
        .iter()
        .map(|step| step.title.as_str())
        .collect();
    let at = |title: &str| {
        titles
            .iter()
            .position(|one| *one == title)
            .unwrap_or_else(|| panic!("no step {title} in {titles:?}"))
    };
    assert!(at("Resistors") < at("Small capacitors"));
    assert!(at("Small capacitors") < at("Controls and switches on the board"));
    assert!(at("Controls and switches on the board") < at("Drill and finish the enclosure"));
    assert!(at("Mount the hardware") < at("Wire it"));
    assert_eq!(at("Final assembly"), titles.len() - 1);
    // What has a way round is called out.
    let diodes = &plan.assembly[at("Diodes")];
    assert!(diodes.mind.contains("band"), "{diodes:?}");
}

#[test]
fn the_wiring_is_of_the_jacks_the_footswitch_the_supply_and_the_lamp() {
    let plan = plan();
    let ends: String = plan
        .wiring
        .iter()
        .map(|wire| format!("{} | {} | {}\n", wire.from, wire.to, wire.carries))
        .collect();
    for thing in [
        "the jack in, its tip",
        "the jack in, its sleeve",
        "the jack out, its tip",
        "the jack out, its sleeve",
        "the socket 9V, its positive pole",
        "the socket 9V, its negative pole",
        "the footswitch, pole 1, common",
        "the footswitch, pole 2, common",
        "the footswitch, pole 3, on",
        "the lamp, its anode",
        "the lamp, its cathode",
        "the board's pad in",
        "the board's pad out",
        "the board's pad 9V",
        "the board's pad gnd",
    ] {
        assert!(ends.contains(thing), "nothing of {thing} in:\n{ends}");
    }
    assert_eq!(plan.wiring.len(), 12, "{ends}");
    for wire in &plan.wiring {
        // Both ends have a place in this box, so each has a length: a
        // straight line and the slack, rounded up.
        let length = wire.length.unwrap_or_else(|| panic!("no length: {wire:?}"));
        assert!(length >= SLACK && length % ROUND == 0, "{wire:?}");
    }
    // By hand: the two off lugs of the footswitch are in one place as
    // far as the box knows, so the link between them is the slack alone.
    let link = plan
        .wiring
        .iter()
        .find(|wire| wire.from.ends_with("pole 1, off") && wire.to.ends_with("pole 2, off"))
        .expect("the link past the circuit");
    assert_eq!(link.length, Some(SLACK));
    // The picture has a number for each wire.
    let picture = plan.wiring_picture(&PAPER).expect("a wiring diagram");
    let svg = &picture.svg;
    assert!(svg.starts_with("<svg"), "{}", &svg[..80.min(svg.len())]);
    for number in 1..=12 {
        assert!(
            svg.contains(&format!(">{number}</text>")),
            "no wire {number}"
        );
    }
}

/// What is said to be off the board gets a wire from each pin to the
/// board's pad on its net, as long as the two places say; a pin with no
/// pad gets none, which the board's own list of what is left says.
#[test]
fn what_is_off_the_board_is_wired_to_the_pads_said_for_it() {
    let mut made = overdrive();
    let ops: Vec<BoardOp> = serde_json::from_value(serde_json::json!([
        { "op": "off", "ref": "RV1", "where": "the face" },
        { "op": "pad", "name": "drive", "net": "d1" },
        { "op": "place", "pad": "drive", "at": [30000, 20000] },
    ]))
    .unwrap();
    made.board = made
        .board
        .changed_by(&ops, &made.circuit, &made.catalogue)
        .unwrap()
        .0;
    let plan = plan_with(&made, &Choices::default(), None, &[]);
    let ends: Vec<String> = plan
        .wiring
        .iter()
        .filter(|wire| wire.to.contains("RV1"))
        .map(|wire| {
            format!(
                "{} | {} | {} | {:?}",
                wire.from, wire.to, wire.carries, wire.length
            )
        })
        .collect();
    // The pad and the control both have a place, so the wire has a
    // length; the wiper's net has no pad yet, and no wire.
    assert_eq!(
        ends,
        ["the board's pad drive | the potentiometer RV1, its pin 1 | d1 | Some(60)"]
    );
    assert_eq!(
        made.board
            .left(&made.circuit, &made.catalogue)
            .iter()
            .filter(|left| left.what == "wire")
            .count(),
        2
    );
}

/// The same build as another circuit would have it: its ground is
/// called `0V`, its supply is under the ground, and the lamp on its box
/// is one of its own parts. The plan follows the circuit: the ground is
/// the net of that class whatever its name, a supply under the ground
/// has its negative pole on its pad, and a part of the circuit is wired
/// as the schematic says and not as the lamp of a bypass.
#[test]
fn the_wiring_follows_the_circuits_ground_its_supplys_sign_and_its_own_lamp() {
    let renamed = |text: &str| text.replace("\"gnd\"", "\"0V\"");
    let circuit = renamed(&fixture("circuits/overdrive.json")).replace(
        "\"net\": \"vcc\", \"voltage\": \"9\"",
        "\"net\": \"vcc\", \"voltage\": \"-9\"",
    );
    assert!(circuit.contains("\"voltage\": \"-9\"") && !circuit.contains("\"gnd\""));
    let enclosure =
        fixture("enclosures/overdrive-125B.json").replace("\"what\": \"lamp\"", "\"what\": \"D1\"");
    let made = Overdrive {
        circuit: Circuit::from_json(&circuit).unwrap(),
        catalogue: parts::seed(),
        board: Board::from_json(&renamed(&fixture(
            "boards/placed/overdrive-125B-routed.json",
        )))
        .unwrap(),
        enclosure: Enclosure::from_json(&enclosure).unwrap(),
    };
    let plan = plan_with(&made, &Choices::default(), None, &[]);
    let ends: Vec<String> = plan
        .wiring
        .iter()
        .map(|wire| format!("{} | {} | {}", wire.from, wire.to, wire.carries))
        .collect();
    let has = |line: &str| {
        assert!(
            ends.iter().any(|one| one == line),
            "no `{line}` in:\n{}",
            ends.join("\n")
        );
    };
    has("the socket 9V, its negative pole | the board's pad 9V | 9V");
    has("the socket 9V, its positive pole | the board's pad 0V | ground");
    has("the jack in, its sleeve | the board's pad 0V | ground");
    assert!(
        !ends.iter().any(|one| one.contains("pad gnd")),
        "{}",
        ends.join("\n")
    );
    // Every wire to the ground has a length: the pad was found.
    for wire in plan.wiring.iter().filter(|wire| wire.carries == "ground") {
        assert!(wire.length.is_some(), "{wire:?}");
    }
    // D1 is the circuit's own: no wire of a bypass lamp, and no note
    // that it is in no schematic.
    assert!(
        !ends
            .iter()
            .any(|one| one.contains("anode") || one.contains("pole 3")),
        "{}",
        ends.join("\n")
    );
    assert!(
        !plan
            .notes
            .iter()
            .any(|note| note.contains("is in no schematic")),
        "{:?}",
        plan.notes
    );
}

/// Whether a build can kill is asked of the run at rest too: a circuit
/// makes voltages its supply ports do not state. With a net at 320 V it
/// is said to; with a run that found none, it is a low-voltage build;
/// and with no run nobody says that it is one.
#[test]
fn a_build_is_low_voltage_only_where_a_run_at_rest_says_so() {
    let made = overdrive();
    let said = |point: Option<&OperatingPoint>| {
        plan_with(&made, &Choices::default(), point, &[])
            .safety
            .join(" ")
    };
    let at = |volts: f64| OperatingPoint {
        nets: [("vcc".to_owned(), 9.0), ("o1".to_owned(), volts)].into(),
        components: BTreeMap::new(),
        ..OperatingPoint::default()
    };
    assert!(said(Some(&at(-320.0))).contains("voltages that can kill"));
    let low = said(Some(&at(4.5)));
    assert!(
        low.contains("A low-voltage build") && !low.contains("can kill"),
        "{low}"
    );
    let unknown = said(None);
    assert!(
        unknown.contains("no run at rest says the same of every net")
            && !unknown.contains("A low-voltage build"),
        "{unknown}"
    );
}

#[test]
fn the_test_sheet_is_the_run_at_rest_each_figure_with_what_it_may_be() {
    let made = overdrive();
    // No run: no figure is made up, and the sheet says how to get them.
    let without = plan_with(&made, &Choices::default(), None, &[]);
    assert!(without.tests.first_power.is_empty());
    assert!(without.tests.no_figures.contains("daudio sim run op"));

    let point = OperatingPoint {
        nets: BTreeMap::from([
            ("vcc".to_owned(), 8.9),
            ("vref".to_owned(), 4.4),
            ("in".to_owned(), 0.0),
            ("bias".to_owned(), 0.6),
        ]),
        components: BTreeMap::new(),
        ..OperatingPoint::default()
    };
    let supplies = [("9V".to_owned(), 9.0, -0.0042)];
    let plan = plan_with(&made, &Choices::default(), Some(&point), &supplies);
    assert!(plan.tests.no_figures.is_empty());
    let reading = |name: &str| -> &Reading {
        plan.tests
            .first_power
            .iter()
            .find(|reading| reading.name == name)
            .unwrap_or_else(|| panic!("no reading {name}"))
    };
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    // A tenth either way of what the run found.
    let vref = reading("vref");
    assert!(close(vref.low, 3.96) && close(vref.high, 4.84), "{vref:?}");
    assert_eq!(vref.expect, "4.40 V, between 3.96 V and 4.84 V");
    // But never held closer than a tenth of a volt.
    let bias = reading("bias");
    assert!(close(bias.low, 0.5) && close(bias.high, 0.7), "{bias:?}");
    // A net at nothing is not on the sheet.
    assert!(
        plan.tests
            .first_power
            .iter()
            .all(|reading| reading.name != "in")
    );
    // The supply's current, a fifth either way, whichever way it was
    // counted.
    let current = reading("9V current");
    assert!(
        close(current.low, 0.00336) && close(current.high, 0.00504),
        "{current:?}"
    );
    assert_eq!(current.unit, "A");
    assert!(
        current.expect.starts_with("4.20 mA at 9.00 V"),
        "{current:?}"
    );
    // The record of a unit has a place for each.
    let record = plan.tests.record.join("\n");
    for name in ["vref", "bias", "9V current", "serial number"] {
        assert!(record.contains(name), "nothing of {name} in {record}");
    }
}

#[test]
fn spares_are_more_for_small_cheap_parts_and_the_batch_is_bought_with_them() {
    // One in ten more, never fewer than two.
    assert_eq!(spares("resistor", 16, 1), 2);
    assert_eq!(spares("resistor", 160, 10), 16);
    assert_eq!(spares("diode", 2, 1), 2);
    // One in twenty, never fewer than one.
    assert_eq!(spares("npn", 2, 1), 1);
    assert_eq!(spares("capacitor_polarized", 50, 10), 3);
    // Of the rest none, and one from ten units on.
    assert_eq!(spares("opamp", 1, 1), 0);
    assert_eq!(spares("opamp", 10, 10), 1);

    let made = overdrive();
    let one = bill(&made.circuit, &made.catalogue, &Kept::default(), None);
    let batch = batch_bill(&one, 10);
    assert_eq!(batch.lines.len(), one.lines.len());
    for (unit, bought) in one.lines.iter().zip(&batch.lines) {
        let fitted = unit.quantity * 10;
        assert_eq!(
            bought.quantity,
            fitted + spares(&unit.kind, fitted, 10),
            "{:?}",
            unit.refs
        );
    }
    // And the plan says so, of ten.
    let choices = Choices {
        units: 10,
        ..Choices::default()
    };
    let plan = plan_with(&made, &choices, None, &[]);
    assert_eq!(plan.units, 10);
    let text = plan.text();
    assert!(text.contains("a production plan for 10 units"), "{text}");
    assert!(text.contains("10 pieces of the board"), "{text}");
}

#[test]
fn what_is_kept_for_building_is_changed_by_operations_and_written_one_way() {
    let kept = Choices::default();
    assert!(kept.is_empty());
    let (ten, said) = kept.changed_by(&BuildOp::Units { units: 10 }).unwrap();
    assert_eq!(said, "10 are built");
    let (ten, said) = ten
        .changed_by(&BuildOp::Board {
            thickness: Some("1.0".to_owned()),
            finish: None,
        })
        .unwrap();
    assert_eq!(said, "the board is ordered 1.0 mm thick, finished HASL");
    let (ten, said) = ten
        .changed_by(&BuildOp::Serial {
            prefix: "OD".to_owned(),
        })
        .unwrap();
    assert_eq!(said, "serial numbers start with OD");
    // Written and read back the same, and the same bytes each time.
    let text = ten.to_json();
    assert_eq!(Choices::from_json(&text).unwrap(), ten);
    assert_eq!(Choices::from_json(&text).unwrap().to_json(), text);
    assert!(text.ends_with('\n'));
    // What cannot be is refused.
    assert!(kept.changed_by(&BuildOp::Units { units: 0 }).is_err());
    assert!(
        kept.changed_by(&BuildOp::Board {
            thickness: None,
            finish: None
        })
        .is_err()
    );
    assert!(
        kept.changed_by(&BuildOp::Serial {
            prefix: "has space".to_owned()
        })
        .is_err()
    );
    assert!(Choices::from_json("{\"format\": 1, \"other\": 2}").is_err());
    // The serial numbers are the prefix and a number of four digits.
    let plan = plan_with(&overdrive(), &ten, None, &[]);
    assert!(plan.serial.starts_with("OD-0001"), "{}", plan.serial);
}

#[test]
fn a_plan_made_from_something_else_is_out_of_date() {
    let plan = plan();
    assert!(!plan.out_of_date("abc"));
    assert!(plan.out_of_date("abd"));
    // The same inputs give the same plan, to the byte.
    assert_eq!(plan.markdown(), self::plan().markdown());
    assert!(
        plan.markdown()
            .contains("made from the project as `abc` names it"),
        "{}",
        plan.markdown()
    );
}

#[test]
fn the_document_has_every_heading_once_in_order_on_sheets_of_a4() {
    let plan = plan();
    let pages = plan.pages(&BTreeMap::new(), &PAPER);
    assert!(pages.len() >= 3, "{} pages", pages.len());
    let headings: Vec<&str> = pages
        .iter()
        .flat_map(|page| page.headings.iter().map(String::as_str))
        .collect();
    assert_eq!(headings, HEADINGS);
    for page in &pages {
        assert!(
            page.svg.starts_with("<svg ")
                && page.svg[..160].contains("width=\"793.7\" height=\"1122.5\""),
            "{}",
            &page.svg[..120]
        );
    }
    // The Markdown has the same headings, and the checklist a box for
    // each thing to do.
    let markdown = plan.markdown();
    for heading in HEADINGS {
        assert_eq!(
            markdown.matches(&format!("\n## {heading}\n")).count(),
            1,
            "{heading}"
        );
    }
    let checklist = plan.checklist();
    assert!(checklist.contains("- [ ] R1: 10k"), "{checklist}");
    assert!(!checklist.contains("- [x]"));
}

#[test]
fn a_units_readings_are_held_to_the_sheet() {
    let tests = Tests {
        first_power: vec![Reading {
            name: "vref".to_owned(),
            expect: "4.45 V, between 4.00 V and 4.89 V".to_owned(),
            low: 4.005,
            high: 4.895,
            unit: "V".to_owned(),
        }],
        ..Tests::default()
    };
    let mut unit = Unit {
        serial: "OD-0001".to_owned(),
        built: "2027-01-31".to_owned(),
        readings: BTreeMap::from([("vref".to_owned(), "4.48".to_owned())]),
        result: "pass".to_owned(),
        ..Unit::default()
    };
    assert_eq!(unit.problems(), Vec::<String>::new());
    assert_eq!(unit.outside(&tests), Vec::<String>::new());
    unit.readings.insert("vref".to_owned(), "3.1".to_owned());
    assert_eq!(
        unit.outside(&tests),
        ["vref read 3.1 V, and the sheet expects 4.45 V, between 4.00 V and 4.89 V"]
    );
    unit.readings
        .insert("vref".to_owned(), "about 4".to_owned());
    assert_eq!(
        unit.outside(&tests),
        ["vref was written `about 4`, which is not a number in V"]
    );
    // What cannot be a record is said.
    for wrong in [
        Unit {
            serial: "no good".to_owned(),
            ..unit.clone()
        },
        Unit {
            built: "31.1.2027".to_owned(),
            ..unit.clone()
        },
        Unit {
            result: "maybe".to_owned(),
            ..unit.clone()
        },
    ] {
        assert!(!wrong.problems().is_empty(), "{wrong:?}");
    }
}
