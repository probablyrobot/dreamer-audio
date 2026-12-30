//! What is laid over a view when it is asked for: a run's voltages and
//! the nets' classes on the schematic and on the board, in the pane's
//! pieces and in a picture.

use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::board::Board;
use daudio_core::circuit::Circuit;
use daudio_core::parts;
use daudio_core::results::OperatingPoint;
use daudio_core::scene::{self, DARK, PAPER};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn overdrive() -> Circuit {
    let text = fs::read_to_string(fixtures().join("circuits/overdrive.json")).unwrap();
    Circuit::from_json(&text).unwrap()
}

/// The overdrive at rest, as a run would find it, near enough.
fn at_rest() -> OperatingPoint {
    let mut point = OperatingPoint::default();
    for (net, volts) in [
        ("vcc", 9.0),
        ("vref", 4.5),
        ("in", 0.0),
        ("gnd", 0.0),
        ("o1", 4.49),
    ] {
        point.nets.insert(net.to_owned(), volts);
    }
    point
}

#[test]
fn a_schematics_picture_shows_results_only_when_asked() {
    let circuit = overdrive();
    let sheet = scene::Sheet {
        stage: None,
        palette: PAPER,
        title: None,
    };
    let plain = scene::picture(&circuit, &sheet).unwrap();
    assert!(!plain.svg.contains("reading:net:"));
    assert!(!plain.svg.contains(".reading"));
    assert_eq!(
        scene::picture_with(&circuit, &sheet, &scene::Over::default()).unwrap(),
        plain
    );

    let items = scene::overlay(&circuit, &at_rest(), &[]);
    assert!(items.iter().any(|item| item.key == "reading:net:vcc"));
    let over = |voltages: bool, heat: bool, classes: bool| {
        let over = scene::Over {
            items: &items,
            voltages,
            heat,
            marks: None,
            classes,
        };
        scene::picture_with(&circuit, &sheet, &over).unwrap().svg
    };
    let with = over(true, false, false);
    assert!(with.contains("data-key=\"reading:net:vcc\""));
    assert!(
        with.contains(">9.00 V</text>"),
        "the supply's voltage is written"
    );
    assert!(with.contains(".scene .reading .volts{display:inline}"));
    assert!(!with.contains("var(--"));
    assert!(
        !with.contains("data-key=\"reading:net:gnd\""),
        "the ground has no reading"
    );
    // Only the heat: the voltages are in it and are not shown.
    let warm = over(false, true, false);
    assert!(warm.contains(".scene .reading .volts{display:none}"));
    assert!(warm.contains(".heat.sch{display:inline}"));
    // The classes need no run.
    let none = scene::Over {
        classes: true,
        ..scene::Over::default()
    };
    let classes = scene::picture_with(&circuit, &sheet, &none).unwrap().svg;
    assert!(classes.contains(".scene .net.signal{opacity:0.35}"));
    assert!(!classes.contains(".classes"));
    assert_eq!(scene::CLASSES_STYLE, ".classes .net.signal{opacity:0.35}");
    assert!(
        plain.svg.contains("class=\"net signal\"") && plain.svg.contains("class=\"net supply\"")
    );
    // The same size either way: an overlay moves nothing.
    assert_eq!(
        scene::picture_with(&circuit, &sheet, &none).unwrap().size,
        plain.size
    );
}

#[test]
fn a_board_has_each_nets_voltage_beside_a_pad_of_it_and_its_nets_by_class() {
    use daudio_core::board::scene::{Seen, Sheet, classes_style, picture, picture_with, readings};
    let circuit = overdrive();
    let catalogue = parts::seed();
    let board = Board::from_json(
        &fs::read_to_string(fixtures().join("boards/placed/overdrive-125B-routed.json")).unwrap(),
    )
    .unwrap();
    let point = at_rest();
    let front = readings(&board, &circuit, &catalogue, &point, Seen::default());
    let keys: Vec<&str> = front.iter().map(|item| item.key.as_str()).collect();
    // In the order of the nets' names, and none for the ground.
    assert_eq!(
        keys,
        [
            "reading:net:in",
            "reading:net:o1",
            "reading:net:vcc",
            "reading:net:vref"
        ]
    );
    let vcc = front
        .iter()
        .find(|item| item.key == "reading:net:vcc")
        .unwrap();
    assert!(
        vcc.svg.starts_with(
            "<g class=\"pcb reading\" data-key=\"reading:net:vcc\" data-net=\"vcc\">\
             <title>vcc at rest: 9.00 V</title><text class=\"volts\""
        ),
        "{}",
        vcc.svg
    );
    // Beside a pad that is on the net: just above one.
    let pads = board.pads(&circuit, &catalogue);
    let middle = [(vcc.bounds[0] + vcc.bounds[2]) / 2.0, vcc.bounds[3] + 0.8];
    assert!(
        pads.iter().any(|pad| pad.net.as_deref() == Some("vcc")
            && (f64::from(pad.at[0]) / 1000.0 - middle[0]).abs() < 1e-6
            && (f64::from(pad.at[1]) / 1000.0 - middle[1]).abs() < 1e-6),
        "{middle:?} is on no pad of vcc"
    );
    // From the back it is mirrored with the board.
    let behind = Seen {
        back: true,
        layers: None,
    };
    let back = readings(&board, &circuit, &catalogue, &point, behind);
    let mirrored = back
        .iter()
        .find(|item| item.key == "reading:net:vcc")
        .unwrap();
    assert!((mirrored.bounds[0] + vcc.bounds[2]).abs() < 1e-6);

    // The nets by class: a rule for each supply and for the ground.
    let style = classes_style(&circuit);
    assert!(style.starts_with(
        ".classes .pcb.copper,.classes .pcb.via,.classes .pcb.air{color:var(--ink,#dde3e9)}"
    ));
    assert!(style.contains(".classes .pcb.copper[data-net=\"vcc\"],"));
    assert!(style.contains(".classes .pcb.air[data-net=\"vcc\"]{color:var(--supply,#e8a23d)}"));
    assert!(style.contains(".classes .pcb.air[data-net=\"gnd\"]{color:var(--ground,#6fae9b)}"));
    assert!(
        !style.contains("data-net=\"in\""),
        "a signal is in the ink, by the first rule"
    );

    let sheet = Sheet {
        seen: Seen::default(),
        palette: DARK,
        title: None,
    };
    let plain = picture(&board, &circuit, &catalogue, &sheet);
    assert_eq!(
        picture_with(&board, &circuit, &catalogue, &sheet, &[], None, false),
        plain
    );
    let coloured = picture_with(&board, &circuit, &catalogue, &sheet, &front, None, true);
    assert!(!coloured.svg.contains("var(--") && !coloured.svg.contains(".classes"));
    assert!(coloured.svg.contains(&format!(
        ".pcb.air[data-net=\"vcc\"]{{color:{}}}",
        DARK.supply
    )));
    assert!(coloured.svg.contains(".pcb.reading .volts{display:inline}"));
    assert!(coloured.svg.contains("data-key=\"reading:net:vcc\""));
    assert_eq!(coloured.size, plain.size);
}
