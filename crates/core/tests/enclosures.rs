//! Enclosures: the two reference boxes in `fixtures/enclosures/` (the
//! overdrive's 125B and the tube amplifier's folded chassis) as place
//! all gives them, with their drawings; what is left and wrong as a box
//! changes; every broken file with its message; and the schemas against
//! the code. Store the fixtures again with
//! `DAUDIO_UPDATE_ENCLOSURES=1 cargo test -p daudio-core --test enclosures`
//! and look at the drawings.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::board::{Board, RULER, SHEET};
use daudio_core::circuit::Circuit;
use daudio_core::enclosure::{
    Check, Enclosure, EnclosureOp, FINISHES, FORMAT, GLOSSES, ITEM_KINDS, MADE_OF, OP_NAMES,
    PANELS, bend_deduction, wanted,
};
use daudio_core::parts::{self, Part};
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn circuit(name: &str) -> Circuit {
    let text = fs::read_to_string(fixtures().join("circuits").join(name)).unwrap();
    Circuit::from_json(&text).unwrap()
}

fn ops(list: Value) -> Vec<EnclosureOp> {
    serde_json::from_value(list).unwrap()
}

/// The enclosure after these changes.
fn made(
    circuit: &Circuit,
    board: Option<&Board>,
    catalogue: &[Part],
    from: &Enclosure,
    list: Value,
) -> Enclosure {
    ops(list).iter().fold(from.clone(), |now, op| {
        now.changed_by(circuit, board, catalogue, op)
            .unwrap_or_else(|problem| panic!("{op:?}: {problem}"))
            .0
    })
}

/// Holds a stored file to what the code gives, or stores it.
fn kept(name: &str, got: &str) {
    let file = fixtures().join("enclosures").join(name);
    if std::env::var_os("DAUDIO_UPDATE_ENCLOSURES").is_some() {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, got).unwrap();
    }
    let expected = fs::read_to_string(&file).unwrap_or_else(|_| {
        panic!(
            "{} is not there; store it with DAUDIO_UPDATE_ENCLOSURES=1",
            file.display()
        )
    });
    assert!(
        got == expected,
        "{} is not what is kept; store it again with DAUDIO_UPDATE_ENCLOSURES=1 and look at it",
        file.display()
    );
}

/// A graphic of ours, as an SVG file has it.
const BOLT: &str = "M14 0 L2 20 H11 L8 36 L22 14 H13 Z";
const BOLT_FILE: &str = "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" \
    viewBox=\"0 0 24 36\" onload=\"alert(1)\">\n<title>a bolt</title>\n<script>fetch('http://x')</script>\n\
    <image href=\"http://example.invalid/a.png\"/>\n<g transform=\"translate(1 1)\">\
    <path id=\"p\" d=\"M14 0 L2 20 H11 L8 36 L22 14 H13 Z\"/></g>\n<circle cx=\"3\" cy=\"3\" r=\"2\"/>\n</svg>\n";

fn overdrive_box() -> (Circuit, Vec<Part>, Enclosure) {
    let circuit = circuit("overdrive.json");
    let catalogue = parts::seed();
    let found = made(
        &circuit,
        None,
        &catalogue,
        &Enclosure::new(),
        json!([
            { "op": "box", "name": "125B" },
            { "op": "material", "id": "AL-DIECAST", "finish": "powder" },
            { "op": "place_all" },
            { "op": "legend", "panel": "top", "at": [33000, 10000], "text": "OVERDRIVE" },
            // Four feet stuck on under it, clear of the lid's screws.
            { "op": "place", "what": "foot1", "kind": "foot", "panel": "bottom", "at": [15000, 16000] },
            { "op": "place", "what": "foot2", "kind": "foot", "panel": "bottom", "at": [50500, 16000] },
            { "op": "place", "what": "foot3", "kind": "foot", "panel": "bottom", "at": [15000, 105500] },
            { "op": "place", "what": "foot4", "kind": "foot", "panel": "bottom", "at": [50500, 105500] },
            // Its artwork: the first design, and a graphic that is ours.
            { "op": "art_colours", "colour": "#2f3338", "ink": "#f2f2f2" },
            { "op": "art_first", "title": "OVERDRIVE" },
            { "op": "art", "id": "bolt", "panel": "top", "colour": "#e8a23d", "mark": {
                "kind": "graphic", "at": [32750, 86000], "size": [7000, 10500],
                "view": [0, 0, 24000, 36000], "paths": [BOLT], "source": "bolt.svg" } },
        ]),
    );
    (circuit, catalogue, found)
}

fn tube_chassis() -> (Circuit, Vec<Part>, Enclosure) {
    let circuit = circuit("tube-amp.json");
    let catalogue = parts::seed();
    let found = made(
        &circuit,
        None,
        &catalogue,
        &Enclosure::new(),
        json!([
            { "op": "shape", "kind": "folded", "size": [430000, 200000, 60000], "thickness": 1500 },
            { "op": "material", "id": "STEEL-SHEET", "finish": "powder" },
            { "op": "place_all" },
            // The output transformer, on the slots of its maker's drawing:
            // Hammond's 1650KA (3400 ohms, 50 W), whose sheet,
            // https://www.hammfg.com/files/parts/pdf/1650KA.pdf, read on
            // 2026-12-26, prints centres of 2.500 by 2.688 in and slots
            // 0.203 in wide: 63.5 by 68.28 mm, and 5.16 mm.
            { "op": "place", "what": "T1", "kind": "transformer", "panel": "top",
              "at": [370000, 140000], "size": [63500, 68280], "drill": 5160 },
        ]),
    );
    (circuit, catalogue, found)
}

/// Numbers of an attribute of every element called `tag` in an SVG: a
/// reader that shares nothing with what wrote it.
fn attributes(svg: &str, tag: &str, names: &[&str]) -> Vec<Vec<f64>> {
    svg.split(&format!("<{tag} "))
        .skip(1)
        .map(|rest| {
            let element = rest.split('>').next().unwrap();
            names
                .iter()
                .map(|name| {
                    element
                        .split(&format!("{name}=\""))
                        .nth(1)
                        .and_then(|rest| rest.split('"').next())
                        .and_then(|text| text.parse().ok())
                        .unwrap_or(f64::NAN)
                })
                .collect()
        })
        .collect()
}

#[test]
fn the_overdrive_gets_a_125b_with_its_controls_jacks_footswitch_and_lamp() {
    let (circuit, catalogue, found) = overdrive_box();
    let on = |panel: &str| -> Vec<(&str, &str)> {
        let mut on: Vec<_> = found
            .items
            .iter()
            .filter(|item| item.panel == panel)
            .map(|item| (item.what.as_str(), item.kind.as_str()))
            .collect();
        on.sort();
        on
    };
    assert_eq!(
        on("top"),
        [
            ("RV1", "control"),
            ("RV2", "control"),
            ("RV3", "control"),
            ("footswitch", "footswitch"),
            ("lamp", "lamp"),
        ]
    );
    assert_eq!(
        on("back"),
        [("9V", "socket"), ("in", "jack"), ("out", "jack")]
    );
    // Seen from above the input is on the right, as a pedal has it: on
    // the back, seen from behind, that is the left.
    let across = |what: &str| {
        found
            .items
            .iter()
            .find(|item| item.what == what)
            .unwrap()
            .at[0]
    };
    assert!(across("in") < across("out"));
    assert!(
        across("RV1") > across("RV3"),
        "RV1 is on the left of the board, seen from its front"
    );

    let check = found.check(&circuit, None, &catalogue);
    assert_eq!(check.left, Vec::<String>::new());
    assert_eq!(check.faults, Vec::<String>::new());
    assert_eq!(check.screens, Some(true));
    assert!(!check.mains);
    // Placing again places nothing and moves nothing.
    let (again, said) = found
        .changed_by(&circuit, None, &catalogue, &EnclosureOp::PlaceAll)
        .unwrap();
    assert_eq!(again, found);
    assert_eq!(said, "everything of the circuit was placed already");

    kept("overdrive-125B.json", &found.to_json());
    assert_eq!(
        Enclosure::from_json(&found.to_json()).unwrap().to_json(),
        found.to_json()
    );

    // The drilling template: a sheet for each panel with a hole, on A4
    // in millimetres, so that a millimetre is one.
    let sheets = found.sheets();
    let names: Vec<&str> = sheets.iter().map(|sheet| sheet.name.as_str()).collect();
    assert_eq!(names, ["top", "back"]);
    for sheet in &sheets {
        assert_eq!(sheet.size, SHEET);
        assert!(
            sheet
                .svg
                .contains("width=\"210mm\" height=\"297mm\" viewBox=\"0 0 210 297\"")
        );
        // The line to hold a ruler to is as long as it says.
        assert!(
            sheet.svg.contains(&format!("M15 24H{}", 15 + RULER / 1000)),
            "{}",
            sheet.name
        );
        kept(
            &format!("drawn/overdrive-125B-{}.svg", sheet.name),
            &sheet.svg,
        );
    }
    // Each hole is drawn where it is and as wide as it is: the panel's
    // corner is 15 mm in and 42 mm down the page.
    let mut drawn = attributes(&sheets[0].svg, "circle", &["cx", "cy", "r"]);
    let mut holes: Vec<Vec<f64>> = found
        .openings()
        .iter()
        .filter(|opening| opening.panel == "top")
        .map(|opening| {
            vec![
                15.0 + f64::from(opening.at[0]) / 1000.0,
                42.0 + f64::from(opening.at[1]) / 1000.0,
                f64::from(opening.drill) / 2000.0,
            ]
        })
        .collect();
    drawn.sort_by(|a, b| a.partial_cmp(b).unwrap());
    holes.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(drawn, holes);
    // Three controls with a tab's hole each, the footswitch and the lamp.
    assert_eq!(holes.len(), 8);
    // The legend is artwork of its own, the panel's size.
    let art = found.legend_art();
    assert_eq!(art.len(), 1);
    assert!(art[0].svg.contains("width=\"65.5mm\" height=\"121.2mm\""));
    assert!(art[0].svg.contains(">OVERDRIVE</text>"));

    // The box and what is on it are lines of the bill.
    let lines: Vec<(String, u32)> = found
        .hardware()
        .into_iter()
        .map(|line| (line.id, line.quantity))
        .collect();
    let expected = [
        ("enclosure", 1),
        ("lid-screw", 4),
        ("knob", 3),
        ("jack-socket", 2),
        ("supply-socket", 1),
        ("footswitch", 1),
        ("lamp-bezel", 1),
        ("foot", 4),
    ];
    assert_eq!(
        lines,
        expected.map(|(id, quantity)| (id.to_owned(), quantity))
    );
}

/// With the board laid out for the box, the controls come through where
/// the board has them, and the board fits.
#[test]
fn a_boards_controls_come_through_where_the_board_has_them() {
    let circuit = circuit("overdrive.json");
    let catalogue = parts::seed();
    let board = Board::from_json(
        &fs::read_to_string(fixtures().join("boards/placed/overdrive-125B.json")).unwrap(),
    )
    .unwrap();
    let found = made(
        &circuit,
        Some(&board),
        &catalogue,
        &Enclosure::new(),
        json!([
            { "op": "box", "name": "125B" },
            { "op": "material", "id": "AL-DIECAST" },
            { "op": "place_all" },
        ]),
    );
    let holes: BTreeMap<String, [i32; 2]> = board
        .face_holes()
        .unwrap()
        .into_iter()
        .filter(|hole| hole.panel == "face")
        .map(|hole| (hole.what, hole.at))
        .collect();
    for name in ["RV1", "RV2", "RV3"] {
        let item = found.items.iter().find(|item| item.what == name).unwrap();
        assert_eq!(item.at, holes[name], "{name}");
    }
    let check = found.check(&circuit, Some(&board), &catalogue);
    assert_eq!(check.faults, Vec::<String>::new());
    assert_eq!(check.left, Vec::<String>::new());

    // A board laid out for another box is said, and one that is too
    // tall for this one is wrong.
    let other = made(
        &circuit,
        Some(&board),
        &catalogue,
        &found,
        json!([{ "op": "box", "name": "1590BB" }]),
    );
    let check = other.check(&circuit, Some(&board), &catalogue);
    assert!(
        check
            .left
            .contains(&"the board is laid out for a 125B, and the box is a 1590BB".to_owned()),
        "{:?}",
        check.left
    );
    let tall = made(
        &circuit,
        Some(&board),
        &catalogue,
        &found,
        json!([{ "op": "board", "at": found.board.unwrap().at, "tall": 30000 }]),
    );
    let check = tall.check(&circuit, Some(&board), &catalogue);
    assert_eq!(
        check.faults,
        ["the board's parts reach 42.3 mm under the top, and the box is 35.3 mm deep inside"]
    );
    let aside = made(
        &circuit,
        Some(&board),
        &catalogue,
        &found,
        json!([{ "op": "board", "at": [1000, 7400] }]),
    );
    let check = aside.check(&circuit, Some(&board), &catalogue);
    assert!(
        check
            .faults
            .iter()
            .any(|fault| fault.starts_with("the board, ")
                && fault.contains("fits the box but not where it is put")
                && fault.contains("2.374 mm too near the left wall")),
        "{:?}",
        check.faults
    );
    // And the holes, which are where the board was, are no longer over
    // its controls: each is said, with how far off it is.
    for name in ["RV1", "RV2", "RV3"] {
        assert!(
            check.faults.iter().any(|fault| {
                fault
                .starts_with(&format!("the hole for {name} is "))
                && fault.ends_with(
                    "18.795 mm away: move the part on the board, or `refit` puts the hole over it"
                )
            }),
            "{:?}",
            check.faults
        );
    }
}

/// A DXF's entities, read by a reader that shares nothing with what
/// wrote it: each as its kind, its layer and its numbers by group code.
fn dxf(text: &str) -> Vec<(String, String, BTreeMap<u32, f64>)> {
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len() % 2, 0, "a DXF is pairs of lines");
    let mut entities = Vec::new();
    for pair in lines.chunks(2) {
        let (code, value) = (pair[0].trim().parse::<u32>().unwrap(), pair[1].trim());
        match code {
            0 => entities.push((value.to_owned(), String::new(), BTreeMap::new())),
            8 => entities.last_mut().unwrap().1 = value.to_owned(),
            2 => {}
            code => {
                entities
                    .last_mut()
                    .unwrap()
                    .2
                    .insert(code, value.parse().unwrap());
            }
        }
    }
    entities
}

#[test]
fn the_tube_amplifier_gets_a_folded_steel_chassis_with_a_flat_pattern() {
    let (circuit, catalogue, found) = tube_chassis();
    // 470 V on a supply: it is taken to be fed from the mains.
    assert!(found.is_mains(&circuit));
    let check = found.check(&circuit, None, &catalogue);
    assert_eq!(check.left, Vec::<String>::new());
    assert_eq!(check.faults, Vec::<String>::new());
    assert!(check.mains);
    let kinds: Vec<&str> = found.items.iter().map(|item| item.kind.as_str()).collect();
    for kind in [
        "mains",
        "fuse",
        "bond",
        "tube_noval",
        "tube_octal",
        "control",
        "jack",
        "lamp",
    ] {
        assert!(kinds.contains(&kind), "no {kind}");
    }
    // Its tubes, one socket each, through the top.
    let tubes: Vec<&str> = found
        .items
        .iter()
        .filter(|item| item.kind.starts_with("tube"))
        .map(|item| {
            assert_eq!(item.panel, "top");
            item.what.as_str()
        })
        .collect();
    let expected: Vec<String> = wanted(&circuit, &catalogue, true)
        .into_iter()
        .filter(|wanted| wanted.kind.starts_with("tube"))
        .map(|wanted| wanted.what)
        .collect();
    assert_eq!(tubes, expected);
    assert!(tubes.len() >= 3, "{tubes:?}");
    kept("tube-amp-chassis.json", &found.to_json());

    // The flat pattern, by hand. A right-angle bend in 1.5 mm sheet with
    // an inside radius of 1.5 mm and a K factor of 0.4: the neutral line
    // is 1.5 + 0.4 * 1.5 = 2.1 mm from the bend's centre, a quarter turn
    // of it is 2.1 * pi / 2 = 3.299 mm, and the two outside lengths it
    // joins overlap by 2 * (1.5 + 1.5) = 6 mm: 6 - 3.299 = 2.701 mm is
    // taken from each bend.
    assert_eq!(bend_deduction(1500), 2701);
    let flat = found.flat().unwrap();
    // Across: flange, top, flange, with two bends between.
    // To the micrometre: half of an odd deduction is not a whole one.
    for (got, outside) in flat.size.iter().zip([430_000, 200_000]) {
        assert!(
            (got - (outside + 2 * 60_000 - 2 * 2701)).abs() <= 1,
            "{got}"
        );
    }
    assert_eq!(flat.bends, 4);
    kept("drawn/tube-amp-chassis-flat.svg", &flat.svg);
    kept("drawn/tube-amp-chassis-flat.dxf", &flat.dxf);

    let entities = dxf(&flat.dxf);
    assert_eq!(entities.first().unwrap().0, "SECTION");
    assert_eq!(entities.last().unwrap().0, "EOF");
    let lines = |layer: &str| -> Vec<&BTreeMap<u32, f64>> {
        entities
            .iter()
            .filter(|(kind, on, _)| kind == "LINE" && on == layer)
            .map(|(_, _, numbers)| numbers)
            .collect()
    };
    // Four bends, each as long as the top is between its bends.
    let bends = lines("BEND");
    assert_eq!(bends.len(), 4);
    let mut lengths: Vec<f64> = bends
        .iter()
        .map(|line| (line[&11] - line[&10]).hypot(line[&21] - line[&20]))
        .collect();
    lengths.sort_by(f64::total_cmp);
    let near = |a: f64, b: f64| (a - b).abs() < 0.002;
    assert!(
        near(lengths[0], 200.0 - 2.701) && near(lengths[3], 430.0 - 2.701),
        "{lengths:?}"
    );
    // The outline is closed (every corner is where two cuts meet) and is
    // as large as the blank; the one cut-out, the mains inlet, is too.
    let cuts = lines("CUT");
    assert_eq!(cuts.len(), 12 + 4);
    let mut ends: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    let key = |x: f64, y: f64| ((x * 1000.0).round() as i64, (y * 1000.0).round() as i64);
    for line in &cuts {
        *ends.entry(key(line[&10], line[&20])).or_default() += 1;
        *ends.entry(key(line[&11], line[&21])).or_default() += 1;
    }
    assert!(ends.values().all(|count| *count == 2), "{ends:?}");
    let most = |code: u32| cuts.iter().map(|line| line[&code]).fold(f64::MIN, f64::max);
    assert!(near(
        most(10).max(most(11)),
        f64::from(flat.size[0]) / 1000.0
    ));
    assert!(near(
        most(20).max(most(21)),
        f64::from(flat.size[1]) / 1000.0
    ));
    // Every round hole is there, as wide as it is, inside the blank.
    let circles: Vec<&BTreeMap<u32, f64>> = entities
        .iter()
        .filter(|(kind, on, _)| kind == "CIRCLE" && on == "CUT")
        .map(|(_, _, numbers)| numbers)
        .collect();
    let round: Vec<_> = found
        .openings()
        .into_iter()
        .filter(|o| o.cut.is_none())
        .collect();
    assert_eq!(circles.len(), round.len());
    let mut radii: Vec<f64> = circles.iter().map(|circle| circle[&40]).collect();
    let mut expected: Vec<f64> = round.iter().map(|o| f64::from(o.drill) / 2000.0).collect();
    radii.sort_by(f64::total_cmp);
    expected.sort_by(f64::total_cmp);
    assert_eq!(radii, expected);
    // A tube's hole in the top is as far from the blank's left edge as
    // it is from the chassis's left side, less the one bend between; and
    // as far from the blank's far edge (a DXF's y goes up) as from the
    // back, the same way.
    let v1 = found
        .items
        .iter()
        .find(|item| item.kind.starts_with("tube"))
        .unwrap();
    let on_flat = circles.iter().find(|circle| {
        near(circle[&10], 60.0 + f64::from(v1.at[0]) / 1000.0 - 2.701)
            && near(
                f64::from(flat.size[1]) / 1000.0 - circle[&20],
                60.0 + f64::from(v1.at[1]) / 1000.0 - 2.701,
            )
    });
    assert!(on_flat.is_some(), "{} is not where it should be", v1.what);
    // The picture has the same holes.
    assert_eq!(attributes(&flat.svg, "circle", &["r"]).len(), round.len());
    assert_eq!(flat.svg.matches("class=\"bend\"").count(), 4);

    // A cast box is only drilled: it has no flat pattern. A cabinet's is
    // its six boards.
    assert!(overdrive_box().2.flat().is_none());
    let cabinet = made(
        &circuit,
        None,
        &catalogue,
        &found,
        json!([{ "op": "shape", "kind": "cabinet", "size": [430000, 200000, 60000], "thickness": 12000 }]),
    );
    let flat = cabinet.flat().unwrap();
    assert_eq!(flat.bends, 0);
    assert_eq!(flat.svg.matches("<path class=\"cut\"").count(), 6);
}

/// The seed's materials, each with a price.
fn priced() -> Vec<Part> {
    let mut catalogue = parts::seed();
    for (id, each) in [
        ("STEEL-SHEET", "1.20"),
        ("AL-SHEET", "4.50"),
        ("PLYWOOD-BIRCH", "2"),
    ] {
        let part = catalogue.iter_mut().find(|part| part.id == id).unwrap();
        part.params
            .insert("cost_per_kg".to_owned(), each.to_owned());
        part.params
            .insert("cost_currency".to_owned(), "EUR".to_owned());
    }
    catalogue
}

#[test]
fn changing_the_material_changes_weight_cost_and_the_screening_check() {
    let (circuit, _, steel) = tube_chassis();
    let catalogue = priced();
    let of = |id: &str| -> Check {
        made(
            &circuit,
            None,
            &catalogue,
            &steel,
            json!([{ "op": "material", "id": id }]),
        )
        .check(&circuit, None, &catalogue)
    };
    // By hand: the top and the four flanges, less every hole, 1.5 mm
    // thick, at the material's density.
    let mut area = 430.0 * 200.0 + 2.0 * 430.0 * 60.0 + 2.0 * 200.0 * 60.0;
    for opening in steel.openings() {
        area -= match opening.cut {
            Some([w, h]) => f64::from(w) * f64::from(h) / 1e6,
            None => std::f64::consts::PI * (f64::from(opening.drill) / 2000.0).powi(2),
        };
    }
    let grams = |density: f64| area * 1.5 * density / 1e6;
    let (in_steel, in_aluminium, in_plywood) =
        (of("STEEL-SHEET"), of("AL-SHEET"), of("PLYWOOD-BIRCH"));
    for (check, density) in [
        (&in_steel, 7850.0),
        (&in_aluminium, 2700.0),
        (&in_plywood, 680.0),
    ] {
        let weight = check.weight.unwrap() as f64;
        // To the gram: the areas are whole square micrometres.
        assert!(
            (weight - grams(density)).abs() <= 1.0,
            "{weight} for {}",
            grams(density)
        );
    }
    assert!(in_steel.weight > in_aluminium.weight && in_aluminium.weight > in_plywood.weight);
    // The cost is the weight at the record's price, to the hundredth.
    let cost = |check: &Check, each: f64| {
        let expected = format!("{:.2} EUR", check.weight.unwrap() as f64 / 1000.0 * each);
        assert_eq!(check.cost.as_deref(), Some(expected.as_str()));
    };
    cost(&in_steel, 1.2);
    cost(&in_aluminium, 4.5);
    cost(&in_plywood, 2.0);
    assert_ne!(in_steel.cost, in_aluminium.cost);
    // Steel and aluminium screen; plywood does not, and with an input in
    // the box that is wrong.
    assert_eq!(in_steel.screens, Some(true));
    assert_eq!(in_aluminium.screens, Some(true));
    assert_eq!(in_plywood.screens, Some(false));
    assert_eq!(in_steel.faults, Vec::<String>::new());
    assert_eq!(in_aluminium.faults, Vec::<String>::new());
    assert_eq!(
        in_plywood.faults,
        [
            "PLYWOOD-BIRCH does not conduct, so the box screens nothing and the input will pick up \
          hum: line it with foil or conductive paint joined to the circuit's ground, or choose a \
          metal"
        ]
    );
    assert!(
        in_plywood
            .notes
            .iter()
            .any(|note| note.contains("no protective earth"))
    );

    // A record that states no price gives no cost, and says so; one with
    // no density gives no weight.
    let seed = parts::seed();
    let check = steel.check(&circuit, None, &seed);
    assert!(check.weight.is_some() && check.cost.is_none());
    assert!(
        check
            .notes
            .iter()
            .any(|note| note.contains("states no `cost_per_kg`")),
        "{:?}",
        check.notes
    );
    let mut bare = seed.clone();
    bare.iter_mut()
        .find(|part| part.id == "STEEL-SHEET")
        .unwrap()
        .params
        .remove("density");
    let check = steel.check(&circuit, None, &bare);
    assert!(check.weight.is_none());
    assert!(
        check
            .notes
            .iter()
            .any(|note| note.contains("states no `density`"))
    );
    // No material is work left, and nothing is said of screening.
    let none = made(&circuit, None, &seed, &steel, json!([{ "op": "material" }]));
    let check = none.check(&circuit, None, &seed);
    assert_eq!(check.left, ["the box is of no material yet"]);
    assert_eq!(check.screens, None);
}

#[test]
fn what_is_in_the_way_or_missing_is_said() {
    let (circuit, catalogue, mut found) = overdrive_box();
    // Of the box and what is through it: its artwork, which follows the
    // controls about and has faults of its own, has its own test.
    found.artwork = Default::default();
    let after = |list: Value| -> Check {
        made(&circuit, None, &catalogue, &found, list).check(&circuit, None, &catalogue)
    };
    // Too near an edge: a potentiometer is 17 mm wide behind the panel.
    let check =
        after(json!([{ "op": "place", "what": "RV3", "panel": "top", "at": [6000, 33000] }]));
    assert_eq!(
        check.faults,
        [
            "RV3 is too near the edge of the top: it is 17 mm wide behind the panel, and the wall \
             is 2.645 mm",
            // And its knob, which is outside, hangs over the edge.
            "RV3's knob, 15 mm across, is over the edge of the top"
        ]
    );
    // In each other's way on one panel.
    let check =
        after(json!([{ "op": "place", "what": "RV1", "panel": "top", "at": [40000, 33000] }]));
    assert_eq!(
        check.faults,
        [
            "RV1 and RV2 are in each other's way on the top",
            "RV1's knob and RV2's knob are in each other's way outside the top: they are 15 mm \
             and 15 mm across"
        ]
    );
    // Round a corner: a jack through the back reaches 22 mm in from the
    // wall's inside, and one
    // put high on its panel is where a control near the back edge hangs
    // 9.1 mm down.
    let check = after(json!([
        { "op": "place", "what": "in", "panel": "back", "at": [16000, 12000] },
        { "op": "place", "what": "RV3", "panel": "top", "at": [48500, 14000] },
    ]));
    assert_eq!(
        check.faults,
        ["RV3 on the top and in on the back meet behind the panels"]
    );
    // Off its panel: it is left to do.
    let check = after(json!([{ "op": "remove", "what": "out" }]));
    assert_eq!(check.left, ["the output out is not through any panel"]);
    // A bare metal box with nothing joining it to ground.
    let check = after(json!([
        { "op": "remove", "what": "in" }, { "op": "remove", "what": "out" },
    ]));
    assert!(
        check.left.contains(
            &"nothing joins the metal box to the circuit's ground: a jack with a metal bush, or \
              an earth stud (`bond`)"
                .to_owned()
        ),
        "{:?}",
        check.left
    );
    // A thing of the circuit that the circuit no longer has.
    let mut fewer = circuit.clone();
    fewer
        .components
        .retain(|component| component.reference != "RV3");
    let check = found.check(&fewer, None, &catalogue);
    assert_eq!(
        check.left,
        ["RV3 is on the top and the circuit has no such thing"]
    );
    // Said to be fed from the mains: an inlet, a fuse and an earth.
    let check = after(json!([{ "op": "mains", "powered": true }]));
    assert_eq!(
        check.left,
        [
            "a metal box fed from the mains has a protective earth: place an earth stud (`bond`) \
             beside the inlet",
            "it is fed from the mains and has no mains inlet (`mains`)",
            "it is fed from the mains and has no fuse holder (`fuse`)",
        ]
    );
    // A vent is its holes, and takes its weight off.
    let vented = made(
        &circuit,
        None,
        &catalogue,
        &found,
        json!([{ "op": "place", "what": "vent", "kind": "vent", "panel": "bottom",
                 "at": [33000, 60000], "size": [40000, 20000], "pitch": 8000 }]),
    );
    let holes: Vec<_> = vented
        .openings()
        .into_iter()
        .filter(|o| o.what == "vent")
        .collect();
    assert_eq!(holes.len(), 5 * 3);
    assert!(holes.iter().all(|hole| hole.drill == 4000));
    let across: Vec<i32> = holes.iter().take(5).map(|hole| hole.at[0]).collect();
    assert_eq!(across, [17000, 25000, 33000, 41000, 49000]);
    // Fifteen holes of 4 mm are about a gram of the lid: the
    // weight is asked before it is rounded.
    let material = found.material_of(&catalogue).unwrap();
    assert!(vented.grams(material).unwrap() < found.grams(material).unwrap() - 0.5);
    // No box at all.
    let check = Enclosure::new().check(&circuit, None, &catalogue);
    assert_eq!(
        check.left,
        ["there is no box yet: choose a standard one, or size one"]
    );
}

#[test]
fn an_operation_refuses_only_what_cannot_be() {
    let (circuit, catalogue, found) = overdrive_box();
    let refused = |from: &Enclosure, op: Value| -> String {
        let op: EnclosureOp = serde_json::from_value(op).unwrap();
        from.changed_by(&circuit, None, &catalogue, &op)
            .unwrap_err()
    };
    assert_eq!(
        refused(&found, json!({ "op": "box", "name": "1590Z" })),
        "there is no box called `1590Z`; there are: 1590A, 1590B, 125B, 1590BB, 1590XX, 1590DD"
    );
    assert_eq!(
        refused(&found, json!({ "op": "material", "id": "2N3904" })),
        "2N3904 is a npn, not a material"
    );
    assert_eq!(
        refused(&found, json!({ "op": "material", "id": "UNOBTAINIUM" })),
        "the catalogue has no part `UNOBTAINIUM`"
    );
    assert!(
        refused(&found, json!({ "op": "material", "finish": "chrome" }))
            .starts_with("`chrome` is not a finish")
    );
    assert!(
        refused(
            &found,
            json!({ "op": "place", "what": "handle", "panel": "top", "at": [0, 0] })
        )
        .starts_with("handle is no control, port, tube or LED of the circuit: say its `kind`")
    );
    assert_eq!(
        refused(&found, json!({ "op": "remove", "what": "RV9" })),
        "RV9 is not placed"
    );
    assert_eq!(
        refused(&Enclosure::new(), json!({ "op": "place_all" })),
        "there is no box yet: choose one, or size one"
    );
    assert!(
        refused(&found, json!({ "op": "shape", "kind": "folded", "size": [5000, 200000, 60000], "thickness": 1500 }))
            .starts_with("a box is from 10 mm to 2 m each way")
    );
    // A tray has no bottom.
    let (_, _, tray) = tube_chassis();
    assert_eq!(
        refused(
            &tray,
            json!({ "op": "place", "what": "vent", "kind": "vent", "panel": "bottom",
            "at": [0, 0], "size": [10000, 10000] })
        ),
        "the box has no panel `bottom`; it has: top, front, back, left, right"
    );
    // A place over the edge is taken, and is work left.
    let (over, _) = found
        .changed_by(
            &circuit,
            None,
            &catalogue,
            &serde_json::from_value(
                json!({ "op": "place", "what": "RV1", "panel": "top", "at": [-5000, 0] }),
            )
            .unwrap(),
        )
        .unwrap();
    assert!(!over.check(&circuit, None, &catalogue).faults.is_empty());
}

#[test]
fn every_broken_file_says_what_is_wrong_with_it() {
    let directory = fixtures().join("enclosures/broken");
    let mut files: Vec<PathBuf> = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ending| ending == "json"))
        .collect();
    files.sort();
    assert!(files.len() >= 6, "{}", files.len());
    for file in files {
        let got = Enclosure::from_json(&fs::read_to_string(&file).unwrap())
            .expect_err(&format!("{} reads", file.display()));
        if std::env::var_os("DAUDIO_UPDATE_ENCLOSURES").is_some() {
            fs::write(file.with_extension("txt"), format!("{got}\n")).unwrap();
        }
        let expected = fs::read_to_string(file.with_extension("txt"))
            .unwrap_or_else(|_| panic!("{} has no .txt beside it", file.display()));
        assert_eq!(got, expected.trim_end(), "{}", file.display());
    }
}

fn keys(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    keys
}

fn listed(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("not a list: {value}"))
        .iter()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_schema_lists_what_the_code_knows() {
    let path = fixtures().join("../schema/enclosure.schema.json");
    let schema: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(schema["properties"]["format"]["const"], FORMAT);
    let defs = &schema["$defs"];
    assert_eq!(listed(&defs["panel"]["enum"]), PANELS);
    assert_eq!(listed(&schema["properties"]["finish"]["enum"]), FINISHES);
    assert_eq!(listed(&schema["properties"]["gloss"]["enum"]), GLOSSES);
    let finish = &defs["finish"]["properties"];
    assert_eq!(listed(&finish["gloss"]["enum"]), GLOSSES);
    assert_eq!(listed(&finish["made_of"]["enum"]), MADE_OF);
    let kinds: Vec<&str> = ITEM_KINDS.iter().map(|kind| kind.name).collect();
    assert_eq!(listed(&defs["item"]["properties"]["kind"]["enum"]), kinds);
    let boxes: Vec<&str> = daudio_core::board::enclosures()
        .iter()
        .map(|known| known.name)
        .collect();
    let shapes = defs["shape"]["oneOf"].as_array().unwrap();
    assert_eq!(listed(&shapes[0]["properties"]["name"]["enum"]), boxes);
    let shape_kinds: Vec<&str> = shapes
        .iter()
        .map(|shape| shape["properties"]["kind"]["const"].as_str().unwrap())
        .collect();
    assert_eq!(shape_kinds, ["box", "folded", "extrusion", "cabinet"]);

    // An enclosure with one of everything: every key the writer writes
    // is a property of the schema, at each level, and the schema has no
    // other.
    let (circuit, catalogue, mut found) = overdrive_box();
    // A picture is the project's: whoever reads the project gives it.
    found.images.insert(
        "00112233445566aa.png".to_owned(),
        std::sync::Arc::new(Vec::new()),
    );
    let full = made(
        &circuit,
        None,
        &catalogue,
        &found,
        json!([
            { "op": "art_candidate", "sides": [
                { "panel": "top", "file": "00112233445566aa.png", "pixels": [800, 1480] } ],
              "by": "openai", "model": "a-model", "prompt": "a heron", "like": "sketch.png",
              "made": "2026-12-29T14:03:11Z" },
            { "op": "mains", "powered": false },
            { "op": "place", "what": "vent", "kind": "vent", "panel": "bottom", "at": [33000, 60000],
              "drill": 3000, "size": [40000, 20000], "pitch": 8000, "body": 0, "behind": 0 },
            { "op": "legend", "panel": "top", "at": [33000, 90000], "text": "BYPASS", "height": 2500 },
            { "op": "finish", "gloss": "satin" },
            { "op": "finish", "what": "RV1", "colour": "#F2E8C9", "made_of": "metal", "gloss": "gloss" },
            { "op": "knob", "what": "RV1", "knob": "davies-1900", "shaft": "round-6.35" },
            { "op": "art_keep", "name": "first" },
        ]),
    );
    let written: Value = serde_json::from_str(&full.to_json()).unwrap();
    assert_eq!(keys(&written), keys(&schema["properties"]));
    assert_eq!(keys(&written["board"]), keys(&defs["board"]["properties"]));
    let candidate = &written["candidates"][0];
    assert_eq!(keys(candidate), keys(&defs["candidate"]["properties"]));
    assert_eq!(
        keys(&candidate["sides"][0]),
        keys(&defs["candidate_side"]["properties"])
    );
    assert_eq!(
        schema["properties"]["candidates"]["maxItems"],
        daudio_core::enclosure::candidate::MOST
    );
    assert_eq!(
        defs["candidate"]["properties"]["prompt"]["maxLength"],
        daudio_core::enclosure::candidate::PROMPT_MOST
    );
    let vent = written["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["what"] == "vent")
        .unwrap();
    // Nothing of a vent stands out to be finished: a control has that.
    let knob = written["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["what"] == "RV1")
        .unwrap();
    assert_eq!(
        knob["finish"],
        json!({ "colour": "#f2e8c9", "made_of": "metal", "gloss": "gloss" })
    );
    assert_eq!(keys(&knob["finish"]), keys(&defs["finish"]["properties"]));
    let mut of_both = keys(vent);
    of_both.extend(keys(knob));
    of_both.sort();
    of_both.dedup();
    assert_eq!(of_both, keys(&defs["item"]["properties"]));
    let legend = written["legends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|legend| legend["text"] == "BYPASS")
        .unwrap();
    assert_eq!(keys(legend), keys(&defs["legend"]["properties"]));
    assert_eq!(keys(&written["shape"]), keys(&shapes[0]["properties"]));
    let (_, _, tray) = tube_chassis();
    let written: Value = serde_json::from_str(&tray.to_json()).unwrap();
    for shape in &shapes[1..] {
        assert_eq!(keys(&written["shape"]), keys(&shape["properties"]));
    }
}

/// `schema/enclosure-op.schema.json` describes the operations there are:
/// the same names in the same order, and each one's fields.
#[test]
fn the_schema_of_operations_names_every_operation() {
    let schema = fs::read_to_string(fixtures().join("../schema/enclosure-op.schema.json")).unwrap();
    let schema: Value = serde_json::from_str(&schema).unwrap();
    let described: Vec<&str> = schema["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|op| op["properties"]["op"]["const"].as_str().unwrap())
        .collect();
    assert_eq!(described, OP_NAMES);
    // One of each, with every field it can have: it reads as an
    // operation, and has no field its schema does not list.
    let examples = json!([
        { "op": "box", "name": "125B" },
        { "op": "shape", "kind": "folded", "size": [430000, 200000, 60000], "thickness": 1500 },
        { "op": "material", "id": "STEEL-SHEET", "finish": "powder" },
        { "op": "material" },
        { "op": "mains", "powered": true },
        { "op": "mains" },
        { "op": "board", "at": [8500, 7400], "under": 11000, "tall": 12000 },
        { "op": "board" },
        { "op": "place", "what": "RV1", "panel": "front", "at": [60000, 30000] },
        { "op": "place", "what": "vent", "kind": "vent", "panel": "top", "at": [60000, 30000],
          "drill": 3000, "size": [40000, 20000], "pitch": 8000, "body": 0, "behind": 0 },
        { "op": "place_all" },
        { "op": "refit" },
        { "op": "remove", "what": "RV1" },
        { "op": "finish", "what": "RV1", "colour": "#f2e8c9", "made_of": "metal", "gloss": "satin" },
        { "op": "finish", "gloss": "none" },
        { "op": "knob", "what": "RV1", "knob": "chicken-head", "shaft": "flat-6" },
        { "op": "legend", "panel": "top", "at": [33000, 30000], "text": "GAIN", "height": 3000 },
        { "op": "art", "id": "a", "panel": "top", "colour": "#ffffff", "mark":
          { "kind": "text", "at": [33000, 60000], "text": "GAIN", "height": 3000, "align": "left", "turn": 90 } },
        { "op": "art", "id": "b", "panel": "top", "mark":
          { "kind": "scale", "what": "RV1", "radius": 8500, "ticks": 11, "from": "0", "to": "10" } },
        { "op": "art", "id": "c", "panel": "top", "mark":
          { "kind": "line", "from": [5000, 60000], "to": [60000, 60000], "width": 300 } },
        { "op": "art", "id": "d", "panel": "top", "mark":
          { "kind": "rect", "at": [33000, 60000], "size": [20000, 8000], "width": 300 } },
        { "op": "art", "id": "e", "panel": "top", "mark":
          { "kind": "circle", "at": [33000, 60000], "radius": 4000, "width": 300 } },
        { "op": "art", "id": "f", "panel": "top", "mark":
          { "kind": "graphic", "at": [33000, 60000], "size": [7000, 10500],
            "view": [0, 0, 24000, 36000], "paths": ["M0 0L1 1Z"], "source": "bolt.svg" } },
        { "op": "unart", "ids": ["a"] },
        { "op": "art_move", "ids": ["a"], "by": [1000, -1000] },
        { "op": "art_cut", "ids": ["f"], "may": true },
        { "op": "art_align", "ids": ["a", "c"], "edge": "left" },
        { "op": "art_colours", "colour": "#2f3338", "ink": "none" },
        { "op": "art_first", "title": "OVERDRIVE", "font": "deco" },
        { "op": "art", "id": "g", "panel": "top", "colour": "#f2e8c9", "mark":
          { "kind": "pattern", "pattern": "waves", "pitch": 6000, "weight": 600, "turn": 15,
            "seed": 7, "clear": 1500 } },
        { "op": "art", "id": "h", "panel": "top", "mark":
          { "kind": "gradient", "to": "#0f4c4c", "turn": 90 } },
        { "op": "art", "id": "i", "panel": "top", "mark":
          { "kind": "text", "at": [33000, 60000], "text": "GAIN", "height": 3000, "font": "deco" } },
        { "op": "art_palette", "name": "cream", "colour": "#f2e8c9" },
        { "op": "art_order", "id": "a", "to": "front" },
        { "op": "art_keep", "name": "first" },
        { "op": "art_take", "name": "first" },
        { "op": "art_drop", "name": "first" },
        { "op": "unlegend", "panel": "top", "text": "GAIN" },
    ]);
    // The painting's, in a list of their own: one list of them all is
    // more than the macro takes.
    let painted = json!([
        { "op": "art", "id": "j", "panel": "top", "mark":
          { "kind": "painting", "view": [0, 0, 65500, 121200], "source": "head.svg", "shapes": [
            { "part": "sky", "d": "M0 0L65.5 0L65.5 121.2L0 121.2Z", "fill": "#c8102e",
              "stroke": "#170a12", "width": 700, "opacity": 90 } ] } },
        { "op": "art_wrap", "id": "k", "over": ["top", "front"], "view": [0, 0, 65500, 161000],
          "source": "wrap.svg", "shapes": [ { "d": "M0 0L65.5 161L0 161Z", "fill": "#c8102e" } ] },
        { "op": "art_part", "id": "j", "part": "sky", "by": [1000, 0],
          "recolour": [["all", "#ec2b1f"]], "to": "back", "remove": false,
          "shapes": [ { "d": "M0 0L65.5 0L0 121.2Z", "fill": "#c8102e" } ] },
        { "op": "art_brief", "said": "a red box", "subject": "a head", "mood": "psychedelic",
          "dominant": "red" },
        { "op": "art_candidate", "sides": [
            { "panel": "top", "file": "00112233445566aa.png", "pixels": [800, 1480] } ],
          "by": "bfl", "model": "a-model", "prompt": "a heron", "made": "2026-12-29T14:03:11Z",
          "like": "sketch.png" },
        { "op": "art_choose", "id": "g1", "back": true },
        { "op": "art_discard", "ids": ["g1"] },
    ]);
    let examples = Value::Array(
        [examples, painted]
            .iter()
            .flat_map(|list| list.as_array().unwrap().clone())
            .collect(),
    );
    let mut seen: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for example in examples.as_array().unwrap() {
        let op: EnclosureOp = serde_json::from_value(example.clone())
            .unwrap_or_else(|error| panic!("{example}: {error}"));
        let _ = op;
        let name = example["op"].as_str().unwrap().to_owned();
        let fields = seen.entry(name).or_default();
        fields.extend(keys(example));
        fields.sort();
        fields.dedup();
    }
    for op in schema["oneOf"].as_array().unwrap() {
        let name = op["properties"]["op"]["const"].as_str().unwrap();
        assert_eq!(seen[name], keys(&op["properties"]), "{name}");
        // What the schema requires, the code requires: without it the
        // operation does not read.
        for required in listed(&op["required"]) {
            if required == "op" {
                continue;
            }
            let mut example = examples
                .as_array()
                .unwrap()
                .iter()
                .find(|example| example["op"] == name && example.get(&required).is_some())
                .unwrap()
                .clone();
            example.as_object_mut().unwrap().remove(&required);
            assert!(
                serde_json::from_value::<EnclosureOp>(example).is_err(),
                "{name} reads without `{required}`"
            );
        }
    }
    // A field no operation has is refused.
    assert!(
        serde_json::from_value::<EnclosureOp>(
            json!({ "op": "box", "name": "125B", "colour": "red" })
        )
        .is_err()
    );
}

/// The pane's drawing of a box: its panels side by side, each seen from
/// outside, and the box itself, turned.
#[test]
fn an_enclosure_is_drawn_as_its_panels_and_as_a_box_that_turns() {
    use daudio_core::enclosure::scene::{STYLE, Seen, Sheet, drawing, picture};
    use daudio_core::scene::{DARK, PAPER};
    let circuit = circuit("overdrive.json");
    let catalogue = parts::seed();
    let boxed = Enclosure::from_json(
        &fs::read_to_string(fixtures().join("enclosures/overdrive-125B.json")).unwrap(),
    )
    .unwrap();
    let near = |a: f64, b: f64| (a - b).abs() < 1e-3;

    // Flat: every panel, and everything through one.
    let flat = drawing(&boxed, &circuit, &catalogue, Seen::default());
    let panels: Vec<&str> = flat
        .items
        .iter()
        .filter_map(|item| item.key.strip_prefix("panel:"))
        .collect();
    assert_eq!(panels, ["top", "bottom", "front", "back", "left", "right"]);
    // A thing of the circuit is the piece the board calls it by; a thing
    // of the box's own is its own.
    for key in [
        "part:RV1",
        "part:RV2",
        "part:RV3",
        "port:in",
        "port:out",
        "port:9V",
        "item:footswitch",
    ] {
        assert!(flat.item(key).is_some(), "no piece {key}");
        assert!(flat.about.contains_key(key), "nothing said of {key}");
    }
    assert_eq!(flat.of.get("RV1").map(String::as_str), Some("part:RV1"));
    assert!(
        !flat.of.contains_key("R1"),
        "a resistor comes through no panel"
    );
    // The top is where it is drawn from: a hole is at its own place.
    let rv1 = boxed.items.iter().find(|item| item.what == "RV1").unwrap();
    assert_eq!(rv1.panel, "top");
    let (x, y) = (f64::from(rv1.at[0]) / 1000.0, f64::from(rv1.at[1]) / 1000.0);
    let piece = flat.item("part:RV1").unwrap();
    assert!(
        piece.svg.contains("transform=\"matrix(1 0 0 1 0 0)\""),
        "{}",
        piece.svg
    );
    assert!(
        // Its body, 17 mm wide about the shaft, and on the left the hole
        // for its tab: 3 mm wide, 7.8 mm from the shaft.
        near(piece.bounds[2], x + 8.5)
            && near(piece.bounds[0], x - 7.8 - 1.5)
            && near((piece.bounds[1] + piece.bounds[3]) / 2.0, y),
        "{:?} for {x}, {y}",
        piece.bounds
    );
    assert_eq!(
        flat.about["part:RV1"][..4],
        [
            ["RV1".to_owned(), "control".to_owned()],
            ["for".to_owned(), "the potentiometer RV1".to_owned()],
            ["panel".to_owned(), "top".to_owned()],
            ["at".to_owned(), format!("{x} mm, {y} mm")],
        ]
    );
    assert_eq!(
        flat.about["panel:top"][0],
        ["top".to_owned(), "65.5 mm by 121.2 mm".to_owned()]
    );
    // The bottom is beside the top, a gap away.
    let (top, bottom) = (
        flat.item("panel:top").unwrap(),
        flat.item("panel:bottom").unwrap(),
    );
    assert!(near(top.bounds[2], 65.5) && near(top.bounds[3], 121.2));
    assert!(bottom.bounds[0] > top.bounds[2] + 10.0 && near(bottom.bounds[1], 0.0));

    // The box, its front to the eye: only the top and the front, by hand.
    // A 125B is 65.5 across, 121.2 from front to back and 39.8 high, tipped
    // 30 degrees: what is a millimetre further back is half of one
    // higher, and a millimetre up is cos 30 of one.
    let solid = |turn: i32| drawing(&boxed, &circuit, &catalogue, Seen { solid: true, turn });
    let seen_panels = |turn: i32| -> Vec<String> {
        solid(turn)
            .items
            .iter()
            .filter_map(|item| item.key.strip_prefix("panel:").map(str::to_owned))
            .collect()
    };
    assert_eq!(seen_panels(0), ["top", "front"]);
    let rise = 39.8 * 30.0_f64.to_radians().cos();
    let straight = solid(0);
    let top = straight.item("panel:top").unwrap().bounds;
    let front = straight.item("panel:front").unwrap().bounds;
    for (got, expected) in top.iter().zip([-32.75, -30.3 - rise, 32.75, 30.3 - rise]) {
        assert!(near(*got, expected), "{top:?}");
    }
    for (got, expected) in front.iter().zip([-32.75, 30.3 - rise, 32.75, 30.3]) {
        assert!(near(*got, expected), "{front:?}");
    }
    // A control on the top: as far across as on its panel, and half as
    // far down the sheet as it is from the back edge.
    let knob = straight.item("part:RV1").unwrap().bounds;
    // Its right edge is its body's, 8.5 mm from the shaft; its left has
    // the tab's hole.
    assert!(near(knob[2], x - 32.75 + 8.5), "{knob:?}");
    assert!(
        near((knob[1] + knob[3]) / 2.0, -30.3 - rise + y / 2.0),
        "{knob:?}"
    );
    // Turned, other sides come round, and the ones that face away are
    // not drawn, nor what is through them.
    assert_eq!(seen_panels(45), ["top", "front", "left"]);
    assert_eq!(seen_panels(90), ["top", "left"]);
    assert_eq!(seen_panels(180), ["top", "back"]);
    assert_eq!(seen_panels(-90), ["top", "right"]);
    assert_eq!(seen_panels(360 + 45), seen_panels(45));
    assert_eq!(solid(-90).turn, 270);
    assert!(
        solid(0).item("port:in").is_none(),
        "the jacks are on the back"
    );
    // From behind, the back is as its panel has it: the input where the
    // panel's own drawing puts it, from the left.
    let jack = boxed.items.iter().find(|item| item.what == "in").unwrap();
    let behind = solid(180);
    let hole = behind.item("port:in").unwrap().bounds;
    assert!(
        near(
            (hole[0] + hole[2]) / 2.0,
            f64::from(jack.at[0]) / 1000.0 - 32.75
        ),
        "{hole:?}"
    );
    // The same things in either look, where they can be seen.
    assert!(
        behind
            .items
            .iter()
            .all(|item| flat.item(&item.key).is_some())
    );
    assert!(behind.solid && !flat.solid);

    // A picture is those pieces with the colours written out.
    let sheet = |seen: Seen, palette| Sheet {
        seen,
        palette,
        title: None,
    };
    let made = picture(
        &boxed,
        &circuit,
        &catalogue,
        &sheet(Seen::default(), PAPER),
        &[],
    );
    assert!(!made.svg.contains("var(--"));
    for item in &flat.items {
        assert!(
            made.svg.contains(&item.svg),
            "{} is not in the picture",
            item.key
        );
    }
    assert!(STYLE.contains(".heat.box{display:none"));
    assert!(!made.svg.contains(".heat.box{display:inline}"));
    kept("pictures/overdrive-125B.svg", &made.svg);
    let chassis = Enclosure::from_json(
        &fs::read_to_string(fixtures().join("enclosures/tube-amp-chassis.json")).unwrap(),
    )
    .unwrap();
    let amplifier = circuit_named("tube-amp.json");
    let turned = Seen {
        solid: true,
        turn: 30,
    };
    let made = picture(&chassis, &amplifier, &catalogue, &sheet(turned, DARK), &[]);
    assert!(!made.svg.contains("var(--"));
    kept("pictures/tube-amp-chassis-solid.svg", &made.svg);
    // A chassis folded from a sheet has no bottom to draw.
    let folded = drawing(&chassis, &amplifier, &catalogue, Seen::default());
    assert!(folded.item("panel:bottom").is_none() && folded.item("panel:top").is_some());
    assert_eq!(folded.of.get("V1a").map(String::as_str), Some("part:V1"));
    assert_eq!(folded.of.get("V1b").map(String::as_str), Some("part:V1"));

    // No box of a known size: nothing to draw.
    let none = drawing(&Enclosure::new(), &circuit, &catalogue, Seen::default());
    assert!(none.items.is_empty() && none.of.is_empty());
}

fn circuit_named(name: &str) -> Circuit {
    circuit(name)
}

/// The heat of the box, laid over its drawing.
#[test]
fn the_heat_of_a_box_is_laid_over_its_drawing() {
    use daudio_core::enclosure::scene::{Seen, Sheet, heat, picture};
    use daudio_core::heat::{Heat, Kept};
    let circuit = circuit("overdrive.json");
    let catalogue = parts::seed();
    let boxed = Enclosure::from_json(
        &fs::read_to_string(fixtures().join("enclosures/overdrive-125B.json")).unwrap(),
    )
    .unwrap();
    let watts = |total: f64| Heat {
        ambient: 25.0,
        under_signal: false,
        total,
        parts: Vec::new(),
        sinks: Vec::new(),
        assumptions: Vec::new(),
    };
    let warm = |total: f64| {
        daudio_core::thermal::derive(
            &circuit,
            &catalogue,
            &watts(total),
            &Kept::default(),
            None,
            Some(&boxed),
        )
        .unwrap()
    };
    // 2 W in a 125B: 31 °C outside and 44 °C inside, as the heat's own
    // test works out.
    let found = warm(2.0);
    let marks = |total: f64, found: &daudio_core::thermal::Thermal| {
        daudio_core::mark::marks(
            &circuit,
            &watts(total),
            Some(found),
            &Kept::default(),
            false,
        )
    };
    let flat = heat(&boxed, None, &found, &marks(2.0, &found), Seen::default());
    let keys: Vec<&str> = flat.iter().map(|item| item.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "heat:panel:top",
            "heat:panel:bottom",
            "heat:panel:front",
            "heat:panel:back",
            "heat:panel:left",
            "heat:panel:right",
            "heat:air",
            "heat:away",
            "heat:away:box:AL-DIECAST, powder",
            "heat:away:vents:none",
        ]
    );
    // 6 K of the 30 K to what may be touched: the scale's first step.
    assert!(
        flat[0].svg.starts_with(
            "<g class=\"heat box b0 fine\" data-key=\"heat:panel:top\"><title>the outside is at \
         31 °C, of 55 °C at most where it is touched: an estimate</title>"
        ),
        "{}",
        flat[0].svg
    );
    assert!(flat[0].svg.contains(">31 °C</text>"));
    assert!(
        flat[6].svg.contains(
            ">the air inside is at 44 °C; 2.00 W of heat ends up in the box (an estimate)</text>"
        ),
        "{}",
        flat[6].svg
    );
    // What takes the heat away is beside the panels, each said to be an
    // estimate where it is one.
    assert!(
        flat[8].svg.contains(">air inside 44 °C</text>"),
        "{}",
        flat[8].svg
    );
    assert!(flat[8].svg.contains(">an estimate of ours</text>"));
    assert!(
        flat[9]
            .svg
            .contains(">all of it leaves through the walls</text>"),
        "{}",
        flat[9].svg
    );
    assert!(!flat[9].svg.contains("an estimate"));
    // What it comes to is said first, in words: nothing is near what
    // it may take, and the figures that matter.
    let verdict = marks(2.0, &found).verdict;
    assert_eq!(verdict.state, "fine");
    assert_eq!(verdict.lead, "All cool: nothing is near what it may take");
    assert_eq!(
        verdict.figures,
        [
            "2.00 W in the box",
            "air inside 44 °C, +19 K over the room",
            "outside 31 °C of the 55 °C that may be touched",
        ]
    );
    assert_eq!(verdict.outside, Some(0));
    assert_eq!(
        verdict.text,
        "All cool: nothing is near what it may take · 2.00 W in the box · air inside 44 °C, \
         +19 K over the room · outside 31 °C of the 55 °C that may be touched"
    );
    // A box at the room's temperature has nothing written on its
    // panels: six times the room's says nothing.
    let cold = warm(0.02);
    let still = heat(&boxed, None, &cold, &marks(0.02, &cold), Seen::default());
    for panel in &still[..6] {
        assert!(panel.svg.contains("px\"></text></g>"), "{}", panel.svg);
    }
    assert_eq!(
        marks(0.02, &cold).verdict.figures[1],
        "air inside 25 °C, +0 K over the room"
    );
    // With its board, the board's outline is on the top, seen through
    // it, where the box says where the board sits.
    let board = Board::from_json(
        &fs::read_to_string(fixtures().join("boards/placed/overdrive-125B.json")).unwrap(),
    )
    .unwrap();
    let with = heat(
        &boxed,
        Some(&board),
        &found,
        &marks(2.0, &found),
        Seen::default(),
    );
    assert_eq!(
        with.iter().any(|item| item.key == "heat:board"),
        boxed.board.is_some()
    );
    // As a box, only on the panels that are seen.
    let turned = Seen {
        solid: true,
        turn: 0,
    };
    let solid = heat(&boxed, None, &found, &marks(2.0, &found), turned);
    let keys: Vec<&str> = solid.iter().map(|item| item.key.as_str()).collect();
    assert_eq!(
        keys[..3],
        ["heat:panel:top", "heat:panel:front", "heat:air"]
    );
    // Too hot to touch is said in the last step's colour, and with a
    // sign and a word.
    let burning = warm(12.0);
    let hot = heat(
        &boxed,
        None,
        &burning,
        &marks(12.0, &burning),
        Seen::default(),
    );
    assert!(
        hot[0].svg.starts_with("<g class=\"heat box b4 over\""),
        "{}",
        hot[0].svg
    );
    assert!(hot[0].svg.contains(">▲ over "), "{}", hot[0].svg);
    // A picture shows them when they are laid over it.
    let sheet = Sheet {
        seen: turned,
        palette: daudio_core::scene::PAPER,
        title: None,
    };
    let made = picture(&boxed, &circuit, &catalogue, &sheet, &solid);
    assert!(made.svg.contains(".heat.box{display:inline}"));
    assert!(made.svg.contains("data-key=\"heat:air\""));
    assert!(!made.svg.contains("var(--"));
    let bare = made_from(&circuit, &catalogue, &boxed);
    let none = daudio_core::thermal::derive(
        &circuit,
        &catalogue,
        &watts(2.0),
        &Kept::default(),
        None,
        Some(&bare),
    )
    .unwrap();
    // No material: no panel is coloured, and why is said.
    let unknown = heat(&bare, None, &none, &marks(2.0, &none), Seen::default());
    assert!(
        unknown
            .iter()
            .all(|item| !item.key.starts_with("heat:panel:"))
    );
    let air = unknown.iter().find(|item| item.key == "heat:air").unwrap();
    assert!(
        air.svg
            .contains("no heat is found for the box: the box is of no material yet"),
        "{}",
        air.svg
    );
}

/// The same box of no material.
fn made_from(circuit: &Circuit, catalogue: &[Part], boxed: &Enclosure) -> Enclosure {
    made(
        circuit,
        None,
        catalogue,
        boxed,
        json!([{ "op": "material" }]),
    )
}

#[test]
fn every_name_is_clear_of_every_hole_and_the_lamp_of_every_control() {
    let (circuit, catalogue, found) = overdrive_box();
    let boxed = |list: Value| made(&circuit, None, &catalogue, &found, list);
    let meets = |a: [i32; 4], b: [i32; 4]| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];

    // As `place_all` leaves it: nothing wrong, every name on its panel
    // and under nothing, and the lamp a millimetre and more from every
    // control.
    assert_eq!(
        found.check(&circuit, None, &catalogue).faults,
        Vec::<String>::new()
    );
    let labels = found.labels(false);
    assert_eq!(labels.len(), found.items.len());
    for label in &labels {
        assert!(label.clear, "{label:?}");
        for item in found.items.iter().filter(|item| item.panel == label.panel) {
            if item.what != label.what {
                assert!(
                    !meets(label.about, item.outline()),
                    "{label:?} under {}",
                    item.what
                );
            }
        }
        for other in labels.iter().filter(|other| other.panel == label.panel) {
            if other.what != label.what {
                assert!(!meets(label.about, other.about), "{label:?} on {other:?}");
            }
        }
    }
    let lamp = found.items.iter().find(|item| item.kind == "lamp").unwrap();
    for control in found.items.iter().filter(|item| item.kind == "control") {
        let (a, b) = (lamp.outline(), control.outline());
        let apart = (a[1] - b[3])
            .max(b[1] - a[3])
            .max(a[0] - b[2])
            .max(b[0] - a[2]);
        assert!(apart >= 1_000, "{} is {apart} from the lamp", control.what);
    }
    // Each control's name is under it.
    let rv2 = labels.iter().find(|label| label.what == "RV2").unwrap();
    // The board is 3.7 mm in from the side and RV2 in its middle.
    assert_eq!(rv2.at[0], 32_700);
    assert!(rv2.about[1] > 37_000 + 8_500);

    // The lamp where it used to be, right under RV2: the check says the
    // outlines all but touch, and RV2's name goes above it, clear.
    let old =
        boxed(json!([{ "op": "place", "what": "lamp", "panel": "top", "at": [33000, 50500] }]));
    assert_eq!(
        old.check(&circuit, None, &catalogue).faults,
        [
            "RV2 and lamp are nearer than 1 mm on the top: their outlines all but touch",
            // And RV2's scale is printed where the lamp's nut sits.
            "the mark `scale-RV2` on the top is under lamp's flange"
        ]
    );
    let rv2 = old
        .labels(false)
        .into_iter()
        .find(|label| label.what == "RV2")
        .unwrap();
    assert!(rv2.clear);
    assert!(rv2.about[3] < 37_000 - 8_500, "{rv2:?}");
    // The drilling template writes the name there too, with the size.
    let sheet = old
        .sheets()
        .into_iter()
        .find(|sheet| sheet.name == "top")
        .unwrap();
    let with_size = old
        .labels(true)
        .into_iter()
        .find(|label| label.what == "RV2")
        .unwrap();
    assert_eq!(with_size.text, "RV2 7.5");
    assert!(sheet.svg.contains(">RV2 7.5</text>"), "{}", sheet.svg);

    // Hemmed in on every side, a name has no clear place, and that is
    // said.
    let hemmed = boxed(json!([
        { "op": "place", "what": "a", "kind": "hole", "panel": "top", "at": [33000, 49000] },
        { "op": "place", "what": "b", "kind": "hole", "panel": "top", "at": [33000, 25000] },
        { "op": "place", "what": "c", "kind": "cutout", "panel": "top", "at": [44500, 37000],
          "size": [3000, 3000] },
        { "op": "place", "what": "d", "kind": "cutout", "panel": "top", "at": [21500, 37000],
          "size": [3000, 3000] },
        { "op": "remove", "what": "lamp" }
    ]));
    let faults = hemmed.check(&circuit, None, &catalogue).faults;
    assert!(
        faults.iter().any(|fault| fault
            == "the name of RV2 has no clear place beside it on the top: every side is under \
                another thing or over the edge; move it or its neighbour"),
        "{faults:?}"
    );

    // A word over a hole would be printed where the panel is cut.
    let worded = boxed(json!([
        { "op": "legend", "panel": "top", "at": [33000, 34000], "text": "TONE" }
    ]));
    let faults = worded.check(&circuit, None, &catalogue).faults;
    assert_eq!(
        faults,
        [
            "the word \"TONE\" on the top is over the hole of RV2: it would be printed where the \
          panel is cut"
        ]
    );
}

/// The overdrive's 125B is held to its maker's figures (Hammond's
/// drawing of the 1590N1, read 2026-12-26: 121.20 by 65.50 outside, the
/// opening 117.70 by 62.00, 104.10 by 49.00 between the corner bosses,
/// four 6-32 screws on centres of 110.00 by 55.50).
#[test]
fn the_overdrives_box_is_checked_against_its_makers_figures() {
    use daudio_core::enclosure::scene::{Seen, drawing};
    let (circuit, catalogue, found) = overdrive_box();
    let board = Board::from_json(
        &fs::read_to_string(fixtures().join("boards/placed/overdrive-125B.json")).unwrap(),
    )
    .unwrap();
    // As place all leaves it, with its board: nothing meets a boss or a
    // wall, tapered as the walls are.
    let check = found.check(&circuit, Some(&board), &catalogue);
    assert_eq!(check.faults, Vec::<String>::new());

    // The lid's four screws: in the drawing of the bottom, and a line
    // of the bill.
    let screws = found.lid_screws();
    // (65.5 - 55.5) / 2 = 5 from a side, (121.2 - 110) / 2 = 5.6 from an end.
    assert_eq!(
        screws,
        [
            [5_000, 5_600],
            [60_500, 5_600],
            [5_000, 115_600],
            [60_500, 115_600]
        ]
    );
    let flat = drawing(&found, &circuit, &catalogue, Seen::default());
    let bottom = flat.item("panel:bottom").unwrap();
    assert_eq!(bottom.svg.matches("<circle class=\"screw\"").count(), 4);
    assert!(
        bottom.svg.contains("r=\"2\""),
        "a hole of 4 mm: {}",
        bottom.svg
    );
    assert_eq!(
        flat.about["panel:bottom"].last().unwrap(),
        &[
            "held by".to_owned(),
            "4 screws (6-32 x 1/2 in cover screw), on centres of 55.5 mm by 110 mm".to_owned()
        ]
    );
    let line = found
        .hardware()
        .into_iter()
        .find(|line| line.id == "lid-screw")
        .unwrap();
    assert_eq!(line.quantity, 4);
    assert_eq!(
        line.description,
        "6-32 x 1/2 in cover screw for the lid, thread 6-32 UNC"
    );
    assert_eq!(line.note, "they come with the box");
    assert!(
        found.hardware()[0]
            .description
            .contains("Hammond Manufacturing 1590N1, with its lid and 4 screws")
    );

    // A boss stands in 6.5 mm across and 6.8 mm along from the opening's
    // corner, which is 1.75 mm in from the outside: it takes the corner
    // as far as 8.25 mm from a side and 8.55 mm from an end. A
    // footswitch is 18 mm wide behind the panel.
    let after = |at: [i32; 2]| -> Vec<String> {
        made(
            &circuit,
            None,
            &catalogue,
            &found,
            json!([{ "op": "place", "what": "footswitch", "panel": "top", "at": at }]),
        )
        .check(&circuit, None, &catalogue)
        .faults
    };
    let footswitch = found
        .items
        .iter()
        .find(|item| item.what == "footswitch")
        .unwrap();
    assert_eq!(footswitch.at, [32_750, 101_200]);
    // Where place all puts it, it is 15.5 mm clear of a boss across:
    // 5 mm towards one, straight or along the diagonal, meets nothing.
    assert_eq!(after([37_750, 101_200]), Vec::<String>::new());
    assert_eq!(after([36_250, 104_700]), Vec::<String>::new());
    // In the corner it does: its body reaches 65.5 - 49 + 9 = 58 mm
    // across, past 57.25, and 105 + 9 = 114 mm down, past 112.65.
    assert_eq!(
        after([49_000, 105_000]),
        ["footswitch on the top meets a corner boss of the lid's screws behind the panel"]
    );
    // And 5 mm back from there, towards the middle, it is clear again.
    assert_eq!(after([44_000, 105_000]), Vec::<String>::new());

    // The board, pushed into a corner, meets the boss too, and the wall
    // where the box is narrower than at its rim.
    let cornered = made(
        &circuit,
        Some(&board),
        &catalogue,
        &found,
        json!([{ "op": "board", "at": [3700, 2000] }]),
    )
    .check(&circuit, Some(&board), &catalogue)
    .faults;
    assert!(
        cornered.contains(
            &"the board meets a corner boss of the lid's screws: cut its corner away or move it"
                .to_owned()
        ),
        "{cornered:?}"
    );
    // A board as wide as the old figure of 60 mm does not fit where it
    // sits, 11 mm under the face: the box is 60.21 mm wide at its floor
    // and 62 mm at its rim, 35.3 mm further down.
    let record = found.record().unwrap();
    let [_, wide] = record.inside_at(11_000);
    assert_eq!(wide, 60_210 + (62_000 - 60_210) * 11_000 / 35_300);
    assert!(wide - 60_000 < 2 * 1_000);
    assert!(wide - 58_000 >= 2 * 1_000);
}

/// The tube amplifier's output transformer is bolted to its chassis on
/// the slots of its maker's drawing. Hammond's sheet for the 1650KA,
/// https://www.hammfg.com/files/parts/pdf/1650KA.pdf, read on
/// 2026-12-26, prints 2.500 in by 2.688 in between the slots and slots
/// 0.203 in wide: 63.5 by 68.28 mm and 5.16 mm, to a hundredth.
#[test]
fn a_transformer_is_bolted_on_its_drawings_mounting_centres() {
    let (circuit, catalogue, found) = tube_chassis();
    assert_eq!((2.500_f64 * 25.4 * 1000.0).round() as i32, 63_500);
    assert_eq!((2.688_f64 * 25.4 * 100.0).round() as i32 * 10, 68_280);
    assert_eq!((0.203_f64 * 25.4 * 100.0).round() as i32 * 10, 5_160);
    let holes: Vec<([i32; 2], i32)> = found
        .openings()
        .into_iter()
        .filter(|opening| opening.what == "T1")
        .map(|opening| (opening.at, opening.drill))
        .collect();
    assert_eq!(
        holes,
        [
            ([370_000 - 31_750, 140_000 - 34_140], 5_160),
            ([370_000 + 31_750, 140_000 - 34_140], 5_160),
            ([370_000 - 31_750, 140_000 + 34_140], 5_160),
            ([370_000 + 31_750, 140_000 + 34_140], 5_160),
        ]
    );
    let bolts = found
        .hardware()
        .into_iter()
        .find(|line| line.id == "transformer-bolt")
        .unwrap();
    assert_eq!(bolts.quantity, 4);
    assert!(
        found
            .text(&found.check(&circuit, None, &catalogue))
            .contains(
                "  T1 (transformer): 4 holes of 5.16 mm on centres of 63.5 mm by 68.28 mm, 370 mm \
                 from the left, 140 mm from the top\n"
            ),
        "{}",
        found.text(&found.check(&circuit, None, &catalogue))
    );

    // Where its bolts go is its drawing's to say: place all leaves it,
    // and it is work left until it is placed with them.
    let mut bare = found.clone();
    bare.items.retain(|item| item.what != "T1");
    assert_eq!(
        bare.check(&circuit, None, &catalogue).left,
        [
            "the transformer T1 is not bolted to any panel: place it as a `transformer`, with \
             the mounting centres of its maker's drawing as its size"
        ]
    );
    let mut unsized_one = found.clone();
    for item in &mut unsized_one.items {
        if item.what == "T1" {
            item.size = None;
        }
    }
    assert!(
        unsized_one.problems().iter().any(|problem| problem
            == "T1 is a transformer and needs its `size`: its mounting centres, across and \
                down, from its maker's drawing"),
        "{:?}",
        unsized_one.problems()
    );
}

/// One change to the overdrive's box, or why it is refused.
fn art_change(found: &Enclosure, op: Value) -> Result<(Enclosure, String), String> {
    let circuit = circuit("overdrive.json");
    let catalogue = parts::seed();
    let op: EnclosureOp = serde_json::from_value(op).unwrap();
    found.changed_by(&circuit, None, &catalogue, &op)
}

/// What the check finds wrong with the artwork after one change.
fn art_faults(found: &Enclosure, op: Value) -> Vec<String> {
    let circuit = circuit("overdrive.json");
    let catalogue = parts::seed();
    let (next, _) = art_change(found, op).unwrap();
    next.check(&circuit, None, &catalogue)
        .faults
        .into_iter()
        .filter(|fault| {
            fault.contains("mark") || fault.contains("letters") || fault.contains("line of")
        })
        .collect()
}

#[test]
fn artwork_is_marks_on_panels_changed_all_or_none_and_checked() {
    let (circuit, catalogue, found) = overdrive_box();
    // The first design: a scale and a name for each control, the title,
    // and the graphic; nothing of it is wrong.
    let names: Vec<&str> = found
        .artwork
        .marks
        .iter()
        .map(|mark| mark.id.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "scale-RV1",
            "name-RV1",
            "scale-RV2",
            "name-RV2",
            "scale-RV3",
            "name-RV3",
            "title",
            "bolt"
        ]
    );
    let check = found.check(&circuit, None, &catalogue);
    assert!(
        !check.faults.iter().any(|fault| fault.contains("mark")),
        "{:?}",
        check.faults
    );
    assert!(
        check
            .notes
            .iter()
            .any(|note| note.contains("knob to be 15 mm across"))
    );
    // Made again, it is the same; and it reads back as it was written.
    let (again, said) =
        art_change(&found, json!({ "op": "art_first", "title": "OVERDRIVE" })).unwrap();
    assert_eq!(
        said,
        "a first design: scale-RV1, name-RV1, scale-RV2, name-RV2, scale-RV3, name-RV3, title; \
         each scale is marked 0 and 10 at its ends, ours: the circuit gives a control a name and \
         no range; `art` with the scale's `from` and `to` says others"
    );
    assert_eq!(again.artwork.marks.len(), found.artwork.marks.len());
    assert_eq!(Enclosure::from_json(&found.to_json()).unwrap(), found);

    // Under a knob, under a nut, by the edge, too small, too thin, too
    // like the box: each is said.
    let rv2 = found
        .items
        .iter()
        .find(|item| item.what == "RV2")
        .unwrap()
        .at;
    let text = |at: [i32; 2], height: i32| {
        json!({ "op": "art", "id": "x", "panel": "top", "mark":
            { "kind": "text", "at": at, "text": "GAIN", "height": height } })
    };
    assert_eq!(
        art_faults(&found, text([rv2[0], rv2[1] + 5000], 3000)),
        ["the mark `x` on the top is under RV2's knob"]
    );
    let switch = found
        .items
        .iter()
        .find(|item| item.what == "footswitch")
        .unwrap()
        .at;
    assert_eq!(
        art_faults(&found, text([switch[0], switch[1] + 8000], 3000)),
        ["the mark `x` on the top is under footswitch's washer"]
    );
    assert_eq!(
        art_faults(&found, text([4000, 60000], 3000)),
        ["the mark `x` is within 1.5 mm of the edge of the top, or over it"]
    );
    assert_eq!(
        art_faults(&found, text([33000, 70000], 1000)),
        ["the letters of `x` are 1 mm high: under 1.2 mm, too small to print"]
    );
    assert_eq!(
        art_faults(
            &found,
            json!({ "op": "art", "id": "x", "panel": "top", "mark":
                { "kind": "line", "from": [10000, 70000], "to": [50000, 70000], "width": 100 } })
        ),
        ["the line of `x` is 0.1 mm wide: under 0.15 mm, too thin to print"]
    );
    assert_eq!(
        art_faults(
            &found,
            json!({ "op": "art", "id": "x", "panel": "top", "colour": "#33373c", "mark":
                { "kind": "circle", "at": [33000, 70000], "radius": 2000 } })
        ),
        ["the mark `x` is #33373c on a box of #2f3338: too alike to be read"]
    );
    // A scale too small to clear its own knob is under it.
    assert_eq!(
        art_faults(
            &found,
            json!({ "op": "art", "id": "scale-RV1", "panel": "top", "mark":
                { "kind": "scale", "what": "RV1", "radius": 6000, "ticks": 11 } })
        ),
        ["the mark `scale-RV1` on the top is under RV1's knob"]
    );

    // What cannot be is refused, and nothing is changed.
    for (op, why) in [
        (
            json!({ "op": "art", "id": "s", "panel": "back", "mark":
                { "kind": "scale", "what": "RV1", "radius": 8500, "ticks": 11 } }),
            "a scale goes round something on its panel, and RV1 is not on the back",
        ),
        (
            json!({ "op": "art", "id": "no good", "panel": "top", "mark":
                { "kind": "circle", "at": [33000, 60000], "radius": 2000 } }),
            "a mark's name is letters, digits, `-` and `_`, at most 40: not `no good`",
        ),
        (
            json!({ "op": "art", "id": "g", "panel": "top", "mark":
                { "kind": "graphic", "at": [33000, 60000], "size": [7000, 10500],
                  "view": [0, 0, 24000, 36000], "paths": ["M0 0\"/><script>"], "source": "x.svg" } }),
            "the mark `g` is not a graphic as one is written",
        ),
        (
            json!({ "op": "art_colours", "colour": "red" }),
            "`red` is no colour: write `#rrggbb`, or a name of the palette, which has none yet",
        ),
        (
            json!({ "op": "unart", "ids": ["nothing"] }),
            "there is no mark `nothing`; there are: scale-RV1, name-RV1, scale-RV2, name-RV2, \
             scale-RV3, name-RV3, title, bolt",
        ),
        (
            json!({ "op": "art_move", "ids": ["scale-RV1"], "by": [1000, 0] }),
            "the scale `scale-RV1` is round RV1 and goes where it goes",
        ),
        (
            json!({ "op": "art_align", "ids": ["title", "bolt"], "edge": "upwards" }),
            "marks are lined up by: left, centre, right, top, middle, bottom; not `upwards`",
        ),
    ] {
        assert_eq!(art_change(&found, op.clone()).unwrap_err(), why, "{op}");
    }

    // Moved, lined up and taken off.
    let place = |found: &Enclosure, id: &str| {
        let mark = found
            .artwork
            .marks
            .iter()
            .find(|mark| mark.id == id)
            .unwrap();
        found.mark_bounds(mark).unwrap()
    };
    let was = place(&found, "bolt");
    let (moved, said) = art_change(
        &found,
        json!({ "op": "art_move", "ids": ["bolt"], "by": [2000, -1000] }),
    )
    .unwrap();
    assert_eq!(said, "moved 2 mm across and -1 mm down: bolt");
    assert_eq!(
        place(&moved, "bolt"),
        [was[0] + 2000, was[1] - 1000, was[2] + 2000, was[3] - 1000]
    );
    let (lined, said) = art_change(
        &moved,
        json!({ "op": "art_align", "ids": ["title", "bolt"], "edge": "centre" }),
    )
    .unwrap();
    assert_eq!(said, "lined up by their centre: title, bolt");
    let (title, bolt) = (place(&lined, "title"), place(&lined, "bolt"));
    assert_eq!((title[0] + title[2]) / 2, (bolt[0] + bolt[2]) / 2);
    let (fewer, said) =
        art_change(&found, json!({ "op": "unart", "ids": ["title", "bolt"] })).unwrap();
    assert_eq!(said, "off the box: title, bolt");
    assert_eq!(fewer.artwork.marks.len(), 6);
}

#[test]
fn a_graphic_is_only_the_paths_of_its_file() {
    use daudio_core::enclosure::art::import_svg;
    // Nothing of the file is followed or kept but its paths' data and
    // its view: no script, no picture, no handler, no address.
    let read = import_svg(BOLT_FILE).unwrap();
    assert_eq!(read.paths, [BOLT]);
    assert_eq!(read.view, [0, 0, 24000, 36000]);
    assert_eq!(
        read.left,
        [
            "not taken, being no path: script, image, circle",
            "the file moves or turns some of its shapes (`transform`), which is not followed: \
             they are where their own numbers put them"
        ]
    );
    for (file, why) in [
        (
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><rect width=\"4\" height=\"4\"/></svg>",
            "the file has no path to take (it has: rect): draw its shapes as paths (a drawing \
             program's \"object to path\")",
        ),
        (
            "<html><path d=\"M0 0L1 1Z\"/></html>",
            "the file has no `viewBox` and no width and height: not an SVG to read",
        ),
    ] {
        assert_eq!(import_svg(file).unwrap_err(), why);
    }
    // A path that is more than a path's data is not one.
    let sly =
        "<svg viewBox=\"0 0 1 1\"><path d=\"M0 0 url(http://x)\"/><path d=\"M0 0L1 1Z\"/></svg>";
    let read = import_svg(sly).unwrap();
    assert_eq!(read.paths, ["M0 0L1 1Z"]);
    assert_eq!(
        read.left,
        ["not taken, being no path: a path that is not one"]
    );
}

#[test]
fn the_artwork_is_written_for_a_printer_with_nothing_under_a_knob() {
    use daudio_core::enclosure::art::{KNOB, Process};
    let (_, _, found) = overdrive_box();
    assert_eq!(found.art_panels(), ["top"]);
    let sheet = found.art_sheet("top", Process::Uv).unwrap();
    kept("drawn/overdrive-125B-art-top-uv.svg", &sheet.svg);
    // At full size: the page is the panel, in millimetres.
    let [w, h] = found.shape.as_ref().unwrap().panel("top").unwrap();
    let (w, h) = (f64::from(w) / 1000.0, f64::from(h) / 1000.0);
    assert!(sheet.svg.starts_with(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\">"
    )));
    // Its layers, by name, in the order they are laid: white under the
    // colour, and the holes to lay it by.
    let layers: Vec<&str> = sheet
        .svg
        .split("<g id=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap())
        .collect();
    assert_eq!(layers, ["white", "colour", "drill"]);
    let layer = |name: &str| {
        let from = sheet.svg.find(&format!("<g id=\"{name}\"")).unwrap();
        let rest = &sheet.svg[from..];
        let to = rest[1..].find("<g id=\"").map_or(rest.len(), |at| at + 1);
        rest[..to].to_owned()
    };
    // The white layer is the colour layer's shapes, all in one ink.
    let (white, colour) = (layer("white"), layer("colour"));
    assert_eq!(
        white.matches("<text").count(),
        colour.matches("<text").count()
    );
    assert!(!white.contains("#f2f2f2") && !white.contains("#e8a23d"));
    assert!(colour.contains("fill=\"#f2f2f2\"") && colour.contains("fill=\"#e8a23d\""));
    // The holes it is laid by are the panel's, each where it is drilled.
    let top: Vec<_> = found
        .openings()
        .into_iter()
        .filter(|o| o.panel == "top")
        .collect();
    let holes = attributes(&layer("drill"), "circle", &["cx", "cy", "r"]);
    assert_eq!(holes.len(), top.len());
    assert_eq!(
        top.len(),
        8,
        "three controls with their tabs, the lamp and the footswitch"
    );
    for (hole, opening) in holes.iter().zip(&top) {
        assert_eq!(
            hole,
            &[
                f64::from(opening.at[0]) / 1000.0,
                f64::from(opening.at[1]) / 1000.0,
                f64::from(opening.drill) / 2000.0
            ]
        );
    }
    // Nothing is under a knob: every word's foot, read out of the file,
    // is further from every control than its knob reaches.
    let words = attributes(&colour, "text", &["x", "y"]);
    assert_eq!(
        words.len(),
        10,
        "three names, six ends of scales, the title"
    );
    for item in found.items.iter().filter(|item| item.kind == "control") {
        let (cx, cy) = (
            f64::from(item.at[0]) / 1000.0,
            f64::from(item.at[1]) / 1000.0,
        );
        for word in &words {
            let apart = (word[0] - cx).hypot(word[1] - cy);
            assert!(
                apart > f64::from(KNOB) / 2000.0,
                "{word:?} is under {}",
                item.what
            );
        }
    }
    // A scale's ticks run 300 degrees: its first and last ticks are 60
    // degrees apart round the bottom of RV1, read out of the file.
    let rv1 = found
        .items
        .iter()
        .find(|item| item.what == "RV1")
        .unwrap()
        .at;
    let ticks = colour
        .split("<path d=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let ends: Vec<[f64; 2]> = ticks
        .split('M')
        .skip(1)
        .map(|tick| {
            let from: Vec<f64> = tick
                .split('L')
                .next()
                .unwrap()
                .split(' ')
                .map(|number| number.parse().unwrap())
                .collect();
            [
                from[0] - f64::from(rv1[0]) / 1000.0,
                from[1] - f64::from(rv1[1]) / 1000.0,
            ]
        })
        .collect();
    // Eleven places, and ten ticks: the one at nine o'clock would lie
    // on the hole of the potentiometer's tab, and is not drawn.
    assert_eq!(ends.len(), 10);
    let angle = |at: [f64; 2]| at[0].atan2(-at[1]).to_degrees();
    assert!((angle(ends[0]) + 150.0).abs() < 0.1, "{}", angle(ends[0]));
    assert!((angle(ends[9]) - 150.0).abs() < 0.1, "{}", angle(ends[9]));
    assert!(angle(ends[4]).abs() < 0.1);
    assert!(ends.iter().all(|end| (angle(*end) + 90.0).abs() > 1.0));

    // For a decal laid face down it is the other way round, with the
    // box's colour carried past the edge and a line to cut by.
    let decal = found
        .art_sheet("top", Process::WaterslideMirrored)
        .unwrap()
        .svg;
    assert!(decal.contains(&format!("<g transform=\"translate({w} 0) scale(-1 1)\">")));
    assert!(decal.contains("<rect x=\"-2\" y=\"-2\""));
    assert!(decal.contains("<g id=\"cut\""));
    // For etching, one colour.
    let etch = found.art_sheet("top", Process::Etch).unwrap().svg;
    assert!(etch.contains("<g id=\"etch\"") && !etch.contains("#f2f2f2"));
}

#[test]
fn the_artwork_lies_on_the_solid_and_is_seen_from_its_side_only() {
    use daudio_core::enclosure::shade::{LOOKS, Look, Raster, shade, surface_of};
    let (_, _, found) = overdrive_box();
    let model = found.model(None, 0).unwrap();
    assert_eq!(model.colour, Some([0x2f, 0x33, 0x38]));
    assert_eq!(model.art.len(), 1);
    let patch = &model.art[0];
    assert_eq!(patch.panel, "top");
    let [x, y, _] = model.size;
    // Just over the face, from corner to corner of the panel.
    assert_eq!(
        patch.corners,
        [[0, 0, -40], [x, 0, -40], [x, y, -40], [0, y, -40]]
    );
    assert!(patch.svg.contains("mask=\"url(#holes)\""));
    // With a picture that is all one red, the top seen from above shows
    // red where no knob or switch is in the way, and from below none.
    let red = Raster {
        width: 2,
        height: 2,
        points: [255, 0, 0, 255].repeat(4),
    };
    let look = |name: &str| Look {
        orbit: LOOKS.iter().find(|(known, _)| *known == name).unwrap().1,
        ..Look::default()
    };
    let colours =
        |solid: &daudio_core::enclosure::solid::Solid| surface_of(solid, None, model.colour, None);
    let reds = |name: &str, art: &[Raster]| {
        shade(
            &model,
            &look(name),
            [120, 160],
            &colours,
            [255, 255, 255],
            art,
        )
        .chunks(4)
        .filter(|point| point[0] > 240 && point[1] < 10 && point[2] < 10)
        .count()
    };
    let from_above = reds("top", std::slice::from_ref(&red));
    assert!(from_above > 3000, "{from_above}");
    assert_eq!(reds("bottom", std::slice::from_ref(&red)), 0);
    assert_eq!(reds("top", &[]), 0);
}

/// An enclosure made for other figures of its box (issue 138): the board
/// is where a 60 mm one was, and the jacks 11 mm from the sides. The
/// board is small enough and only in the wrong place, and that is what is
/// said; one operation puts it and what place all placed where they go.
#[test]
fn a_board_in_the_wrong_place_is_said_to_be_so_and_refit_puts_it_right() {
    let circuit = circuit("overdrive.json");
    let catalogue = parts::seed();
    let board = Board::from_json(
        &fs::read_to_string(fixtures().join("boards/placed/overdrive-125B.json")).unwrap(),
    )
    .unwrap();
    let (_, _, now) = overdrive_box();
    let good = now.board.unwrap();
    let old = made(
        &circuit,
        Some(&board),
        &catalogue,
        &now,
        json!([
            { "op": "board", "at": [2750, good.at[1]] },
            { "op": "place", "what": "in", "panel": "back", "at": [11000, 19750] },
            { "op": "place", "what": "vent", "kind": "vent", "panel": "left", "at": [60000, 20000],
              "size": [20000, 8000] },
        ]),
    );
    let faults = old.check(&circuit, Some(&board), &catalogue).faults;
    // Where the board's near face is, 2.9 mm of floor and 10.7 mm down,
    // the maker's box is 60.21 + (62 - 60.21) * 10.7 / 35.3 = 60.753 mm
    // wide: its left wall is (65.5 - 60.753) / 2 = 2.374 mm in, and the
    // board is to be 1 mm from it, so 2.75 mm is 0.624 mm too near.
    assert!(
        faults.contains(
            &"the board, 58 mm by 62 mm, fits the box but not where it is put, 2.75 mm from the \
              left and 26 mm from the back: it is 0.624 mm too near the left wall, with 1 mm to \
              spare. It fits at 3.374 mm and 26 mm; `refit` puts it and what place all placed \
              where they go in this box"
                .to_owned()
        ),
        "{faults:#?}"
    );
    assert!(!faults.iter().any(|fault| fault.contains("does not fit")));
    let (after, said) = old
        .changed_by(&circuit, Some(&board), &catalogue, &EnclosureOp::Refit)
        .unwrap();
    assert_eq!(said, "put in, the board where place all puts them now");
    assert_eq!(after.board, now.board);
    assert_eq!(
        after.check(&circuit, Some(&board), &catalogue).faults,
        Vec::<String>::new()
    );
    // What is the enclosure's own stays.
    assert!(after.items.iter().any(|item| item.what == "vent"));
    // Again, it changes nothing.
    let (again, said) = after
        .changed_by(&circuit, Some(&board), &catalogue, &EnclosureOp::Refit)
        .unwrap();
    assert_eq!(said, "everything is where place all puts it already");
    assert_eq!(again, after);
}

/// A kind that is a maker's part says whose sheet it was read from and
/// when, and what that sheet does not state is said and not filled in.
#[test]
fn a_kind_says_whose_sheet_its_figures_are_and_what_the_sheet_lacks() {
    for kind in &ITEM_KINDS {
        if let Some(sheet) = kind.sheet {
            assert!(sheet.page.starts_with("https://"), "{}", kind.name);
            assert_eq!(sheet.day.len(), 10, "{}", kind.name);
            assert!(
                !kind.said.is_empty(),
                "{} says nothing of its figures",
                kind.name
            );
        } else {
            // Ours, and said to be, or nothing but a hole.
            assert!(
                kind.said.starts_with("ours") || kind.said.is_empty(),
                "{}",
                kind.name
            );
            assert!(kind.lacks.is_empty(), "{}", kind.name);
        }
    }
    let named = |name: &str| ITEM_KINDS.iter().find(|kind| kind.name == name).unwrap();
    // Belton's sockets are screwed on: 28 mm apart for nine pins, 40 mm
    // for eight, each hole ISO 273's for M3.
    assert_eq!(named("tube_noval").ears, Some([28_000, 3_400]));
    assert_eq!(named("tube_octal").ears, Some([40_000, 3_400]));
    // Schurter's inlet: a cut-out of 28 by 20 mm, two holes 40 mm apart,
    // under a flange of 48 by 23 mm.
    let inlet = named("mains");
    assert_eq!(inlet.cut, Some([28_000, 20_000]));
    assert_eq!(inlet.ears, Some([40_000, 3_500]));
    assert_eq!(inlet.outside.unwrap().size, [48_000, 23_000]);

    // The tube amplifier's chassis has the screws' holes of each socket
    // and of its inlet, and the four of its transformer.
    let (circuit, catalogue, found) = tube_chassis();
    let holes = found.openings();
    for item in found
        .items
        .iter()
        .filter(|item| item.kind.starts_with("tube"))
    {
        let apart = named(&item.kind).ears.unwrap()[0];
        let beside: Vec<i32> = holes
            .iter()
            .filter(|hole| hole.what == item.what && hole.drill == 3_400)
            .map(|hole| hole.at[0] - item.at[0])
            .collect();
        assert_eq!(beside, [-apart / 2, apart / 2], "{}", item.what);
    }
    assert_eq!(
        holes
            .iter()
            .filter(|hole| hole.what == "mains" && hole.drill == 3_500)
            .count(),
        2
    );
    assert_eq!(holes.iter().filter(|hole| hole.what == "T1").count(), 4);
    // Screws for them are in the bill: two for each socket and the inlet.
    let sockets = found
        .items
        .iter()
        .filter(|item| item.kind.starts_with("tube"))
        .count();
    let bill = found.hardware();
    let line = |id: &str| bill.iter().find(|line| line.id == id).unwrap();
    assert_eq!(line("socket-screw").quantity as usize, 2 * (sockets + 1));
    assert!(
        line("mains-inlet")
            .description
            .ends_with("checked as Schurter 6100-3")
    );
    assert!(
        line("tube-socket-octal")
            .description
            .ends_with("checked as Belton VT8-ST")
    );

    // What a sheet does not state is said once, and not checked.
    let check = found.check(&circuit, None, &catalogue);
    let said: Vec<&String> = check
        .notes
        .iter()
        .filter(|note| note.contains("whose sheet does not state"))
        .collect();
    assert!(
        said.iter().any(|note| note.starts_with(
            "an octal tube's socket, with its two screws is taken to be Belton VT8-ST"
        ) && note
            .ends_with("does not state the hole in the chassis: that is not checked")),
        "{said:?}"
    );

    // An inlet too near the panel's edge: its flange is over it, though
    // its cut-out is not.
    let moved = made(
        &circuit,
        None,
        &catalogue,
        &found,
        json!([{ "op": "place", "what": "mains", "panel": "back", "at": [20000, 30000] }]),
    );
    let faults = moved.check(&circuit, None, &catalogue).faults;
    assert!(
        faults.contains(&"mains's flange, 48 mm across, is over the edge of the back".to_owned()),
        "{faults:?}"
    );

    // A foot is stuck on: it has no hole, and is in the bill.
    let (_, _, pedal) = overdrive_box();
    assert!(
        pedal
            .openings()
            .iter()
            .all(|hole| !matches!(hole.what.as_str(), "foot1" | "foot2" | "foot3" | "foot4"))
    );
    let bill = pedal.hardware();
    let feet = bill.iter().find(|line| line.id == "foot").unwrap();
    assert_eq!(feet.quantity, 4);
    assert_eq!(
        feet.description,
        "foot that sticks on: checked as Hammond 1421T2"
    );
}

/// A finish is of the piece of a thing that stands furthest out of its
/// panel, and of the box: it is kept through a move, `none` is the
/// usual again, and the solid and its shaded picture are drawn with it.
#[test]
fn a_finish_is_of_the_knob_the_lens_and_the_box_and_is_drawn() {
    use daudio_core::enclosure::shade::{LOOKS, Look, SHINES, shade, sheen, surface_of};
    let (circuit, catalogue, found) = overdrive_box();
    let change = |from: &Enclosure, op: Value| {
        let op: EnclosureOp = serde_json::from_value(op).unwrap();
        from.changed_by(&circuit, None, &catalogue, &op)
    };
    let shine = |gloss: &str| SHINES.iter().find(|(name, _)| *name == gloss).unwrap().1;

    // Nothing said: nothing written, and every piece its kind's usual.
    assert!(!found.to_json().contains("\"finish\": {") && !found.to_json().contains("gloss"));
    let plain = found.model(None, 0).unwrap();
    assert!(plain.solids.iter().all(|solid| solid.finish.is_none()));

    let (cream, said) = change(
        &found,
        json!({ "op": "finish", "what": "RV1", "colour": "#F2E8C9", "gloss": "gloss" }),
    )
    .unwrap();
    assert_eq!(said, "RV1 is #f2e8c9, gloss");
    let (lit, said) = change(
        &cream,
        json!({ "op": "finish", "what": "lamp", "colour": "#30c040" }),
    )
    .unwrap();
    assert_eq!(said, "lamp is #30c040");
    let (dressed, said) = change(
        &lit,
        json!({ "op": "finish", "colour": "#7a1f1f", "gloss": "gloss" }),
    )
    .unwrap();
    assert_eq!(said, "the box is #7a1f1f, gloss");
    assert_eq!(dressed.artwork.colour.as_deref(), Some("#7a1f1f"));
    assert!(dressed.problems().is_empty());
    // What is written reads back as the same thing.
    assert_eq!(Enclosure::from_json(&dressed.to_json()).unwrap(), dressed);
    let words = dressed.text(&dressed.check(&circuit, None, &catalogue));
    assert!(words.contains("look: #7a1f1f, gloss"), "{words}");
    assert!(words.contains("from the top; #f2e8c9, gloss"), "{words}");

    // Of the control, the knob and nothing else; of the lamp, its lens
    // and not its bezel.
    let model = dressed.model(None, 0).unwrap();
    let finished: Vec<(&str, &str)> = model
        .solids
        .iter()
        .filter(|solid| solid.finish.is_some())
        .map(|solid| (solid.name.as_str(), solid.role))
        .collect();
    assert_eq!(finished, [("RV1", "knob"), ("lamp", "lamp")]);
    let surface = |model: &daudio_core::enclosure::solid::Model, name: &str, role: &str| {
        let solid = model
            .solids
            .iter()
            .find(|solid| solid.name == name && solid.role == role)
            .unwrap();
        surface_of(
            solid,
            dressed.finish.as_deref(),
            model.colour,
            model.gloss.as_deref(),
        )
    };
    let knob = surface(&model, "RV1", "knob");
    assert_eq!(knob.colour, [0xf2, 0xe8, 0xc9]);
    assert!((knob.shine - shine("gloss")).abs() < 1e-6);
    // The other knobs are as they were, and so is this one's nut.
    assert_eq!(
        surface(&model, "RV2", "knob"),
        surface(&plain, "RV2", "knob")
    );
    assert_eq!(surface(&model, "RV1", "nut"), surface(&plain, "RV1", "nut"));
    assert_eq!(surface(&model, "lamp", "lamp").colour, [0x30, 0xc0, 0x40]);
    // The lens keeps its kind's gloss where none is said.
    assert!((surface(&model, "lamp", "lamp").shine - shine("gloss")).abs() < 1e-6);
    // The box: its colour and its gloss, in place of its powder coat's.
    let wall = surface(&model, "body", "wall");
    assert_eq!(wall.colour, [0x7a, 0x1f, 0x1f]);
    assert!((wall.shine - shine("gloss")).abs() < 1e-6);
    assert!((surface(&plain, "body", "wall").shine - shine("matte")).abs() < 1e-6);
    // The page is given the same.
    let given = model.json(dressed.finish.as_deref());
    let of_knob = given["solids"]
        .as_array()
        .unwrap()
        .iter()
        .find(|solid| solid["name"] == "RV1" && solid["role"] == "knob")
        .unwrap();
    assert_eq!(of_knob["colour"], json!([0xf2, 0xe8, 0xc9]));
    assert!((of_knob["shine"].as_f64().unwrap() - f64::from(shine("gloss"))).abs() < 1e-6);

    // Made of metal with no colour said, it is the metal's.
    let (metal, _) = change(
        &found,
        json!({ "op": "finish", "what": "RV1", "made_of": "metal" }),
    )
    .unwrap();
    let of_metal = metal.model(None, 0).unwrap();
    assert_eq!(
        surface(&of_metal, "RV1", "knob"),
        surface(&plain, "RV1", "nut")
    );

    // The picture from above has the knob's cream where the plain one
    // has none, and the box's red.
    let from_above = Look {
        orbit: LOOKS.iter().find(|(name, _)| *name == "top").unwrap().1,
        ..Look::default()
    };
    let count =
        |model: &daudio_core::enclosure::solid::Model, of: &Enclosure, like: fn(&[u8]) -> bool| {
            let colours = |solid: &daudio_core::enclosure::solid::Solid| {
                surface_of(
                    solid,
                    of.finish.as_deref(),
                    model.colour,
                    model.gloss.as_deref(),
                )
            };
            shade(model, &from_above, [120, 160], &colours, [0, 0, 0], &[])
                .chunks(4)
                .filter(|point| like(point))
                .count()
        };
    let cream_like: fn(&[u8]) -> bool = |point| {
        point[0] > 150
            && point[1] > point[2].saturating_add(10)
            && point[0] > point[1]
            && point[2] > 100
    };
    let red_like: fn(&[u8]) -> bool = |point| point[0] > 90 && point[1] < 70 && point[2] < 70;
    assert_eq!(count(&plain, &found, cream_like), 0);
    assert!(count(&model, &dressed, cream_like) > 40);
    // The plain one's only red is its lamp's lens.
    assert!(count(&plain, &found, red_like) < 20);
    assert!(count(&model, &dressed, red_like) > 2000);

    // A sheen is most where a face lies half way between the light and
    // the eye, and none on a face turned away from both.
    let light = [-0.45_f64, 0.65, 0.62];
    let long = light.iter().map(|part| part * part).sum::<f64>().sqrt();
    let light = light.map(|part| part / long);
    let half = [light[0], light[1], light[2] + 1.0];
    let long = half.iter().map(|part| part * part).sum::<f64>().sqrt();
    assert!((sheen(half.map(|part| part / long), light) - 1.0).abs() < 1e-9);
    assert!(sheen([0.0, 0.0, 1.0], light) < 0.5);
    assert!(sheen([0.0, -1.0, 0.0], light).abs() < 1e-12);

    // Kept through a move, and `none` is the usual again: all of a
    // finish gone leaves none written.
    let (moved, _) = change(
        &dressed,
        json!({ "op": "place", "what": "RV1", "panel": "top", "at": [20000, 30000] }),
    )
    .unwrap();
    let of = |from: &Enclosure| {
        from.items
            .iter()
            .find(|item| item.what == "RV1")
            .unwrap()
            .finish
            .clone()
    };
    assert_eq!(of(&moved), of(&dressed));
    let (half_way, said) = change(
        &moved,
        json!({ "op": "finish", "what": "RV1", "colour": "none" }),
    )
    .unwrap();
    assert_eq!(said, "RV1 is gloss");
    let (bare, said) = change(
        &half_way,
        json!({ "op": "finish", "what": "RV1", "gloss": "none" }),
    )
    .unwrap();
    assert_eq!(said, "RV1 looks as its kind usually does");
    assert_eq!(of(&bare), None);
    let (usual, said) = change(
        &dressed,
        json!({ "op": "finish", "colour": "none", "gloss": "none" }),
    )
    .unwrap();
    assert_eq!(
        said,
        "the box is its usual colour, as shiny as its finish is"
    );
    assert_eq!(
        (usual.artwork.colour.clone(), usual.gloss.clone()),
        (None, None)
    );

    // Refused: only what cannot be.
    for (op, why) in [
        (json!({ "op": "finish", "what": "RV1" }), "say a `colour`"),
        (
            json!({ "op": "finish", "what": "RV9", "gloss": "matte" }),
            "RV9 is not placed",
        ),
        (
            json!({ "op": "finish", "made_of": "metal" }),
            "is its `material`",
        ),
        (
            json!({ "op": "finish", "what": "RV1", "colour": "cream" }),
            "written as `#rrggbb`",
        ),
        (
            json!({ "op": "finish", "what": "RV1", "gloss": "shiny" }),
            "`shiny` is not a gloss",
        ),
        (
            json!({ "op": "finish", "gloss": "shiny" }),
            "`shiny` is not a gloss",
        ),
        (
            json!({ "op": "finish", "what": "RV1", "made_of": "wood" }),
            "there are: plastic, metal",
        ),
    ] {
        let problem = change(&dressed, op.clone()).unwrap_err();
        assert!(problem.contains(why), "{op}: {problem}");
    }
    let (vented, _) = change(
        &found,
        json!({ "op": "place", "what": "vent", "kind": "vent", "panel": "back", "at": [30000, 15000],
                "drill": 3000, "size": [20000, 8000], "pitch": 6000 }),
    )
    .unwrap();
    let problem = change(
        &vented,
        json!({ "op": "finish", "what": "vent", "colour": "#000000" }),
    )
    .unwrap_err();
    assert!(
        problem.contains("nothing stands out of its panel"),
        "{problem}"
    );
}

/// The chassis as its pane lists it: each thing with its place written
/// out and what its finish is drawn with, said or its kind's usual, and
/// the box's look.
#[test]
fn the_chassis_is_listed_with_each_things_place_and_look() {
    let (circuit, catalogue, found) = overdrive_box();
    let listed = found.chassis(&circuit).unwrap();
    assert_eq!(listed.look.name.as_deref(), Some("125B"));
    assert_eq!(listed.look.material.as_deref(), Some("AL-DIECAST"));
    // Its artwork says the box's colour; its gloss is its powder coat's.
    assert_eq!(
        (listed.look.colour.as_str(), listed.look.colour_said),
        ("#2f3338", true)
    );
    assert_eq!(
        (listed.look.gloss, listed.look.gloss_said),
        ("matte", false)
    );
    let names: Vec<&str> = listed.panels.iter().map(|panel| panel.name).collect();
    assert_eq!(names, PANELS);
    assert_eq!(listed.panels[0].said, "65.5 mm by 121.2 mm");
    assert_eq!(listed.things.len(), found.items.len());
    let of = |listed: &daudio_core::enclosure::chassis::Chassis, what: &str| {
        listed
            .things
            .iter()
            .find(|thing| thing.what == what)
            .unwrap()
            .clone()
    };
    let knob = of(&listed, "RV1");
    assert_eq!(knob.key, "part:RV1");
    assert_eq!(knob.place, "52.1 mm, 37 mm");
    assert_eq!(
        (knob.piece, knob.colour.as_deref(), knob.made_of, knob.gloss),
        (
            Some("knob"),
            Some("#1c1d20"),
            Some("plastic"),
            Some("satin")
        )
    );
    assert!(!knob.colour_said && !knob.made_of_said && !knob.gloss_said && knob.finish.is_none());
    let lamp = of(&listed, "lamp");
    assert_eq!(
        (lamp.piece, lamp.colour.as_deref(), lamp.made_of, lamp.gloss),
        (Some("lamp"), Some("#e04a3a"), None, Some("gloss"))
    );
    assert_eq!(of(&listed, "in").key, "port:in");

    // Said, it is what is said; and a vent has nothing to finish.
    let dressed = made(
        &circuit,
        None,
        &catalogue,
        &found,
        json!([
            { "op": "finish", "what": "RV1", "colour": "#f2e8c9", "made_of": "metal" },
            { "op": "finish", "colour": "none", "gloss": "gloss" },
            { "op": "place", "what": "vent", "kind": "vent", "panel": "back", "at": [30000, 34000],
              "drill": 2000, "size": [20000, 4000], "pitch": 5000 },
        ]),
    );
    let listed = dressed.chassis(&circuit).unwrap();
    let knob = of(&listed, "RV1");
    assert_eq!(
        (knob.colour.as_deref(), knob.made_of, knob.gloss),
        (Some("#f2e8c9"), Some("metal"), Some("gloss"))
    );
    assert!(knob.colour_said && knob.made_of_said && !knob.gloss_said);
    assert_eq!(knob.finish.as_deref(), Some("#f2e8c9, metal"));
    // The box: its powder coat's own colour again, and a gloss said.
    assert_eq!(
        (listed.look.colour.as_str(), listed.look.colour_said),
        ("#2f3338", false)
    );
    assert_eq!((listed.look.gloss, listed.look.gloss_said), ("gloss", true));
    let vent = of(&listed, "vent");
    assert_eq!((vent.piece, vent.colour, vent.gloss), (None, None, None));

    // No box of a known size, no listing; the names to choose among are
    // the ones the operations take.
    assert!(Enclosure::new().chassis(&circuit).is_none());
    let choices = daudio_core::enclosure::chassis::choices();
    assert_eq!(choices.finishes, FINISHES);
    assert_eq!(choices.glosses, GLOSSES);
    assert_eq!(choices.made_of, MADE_OF);
    assert_eq!(choices.panels, PANELS);
    assert_eq!(choices.kinds.len(), ITEM_KINDS.len());
    assert!(choices.boxes.contains(&"125B"));
}

/// A length the catalogue writes as a fraction of an inch, in
/// millimetres.
fn inches(whole: f64, parts: f64, of: f64) -> f64 {
    (whole + parts / of) * 25.4
}

/// A solid's extents on its panel and out of it, for a thing on the
/// top: across, along, and from how far out to how far out.
fn extents(solid: &daudio_core::enclosure::solid::Solid) -> [[f64; 2]; 3] {
    let mut found = [[f64::MAX, f64::MIN]; 3];
    for point in &solid.points {
        // On the top a place is its own two lengths, and out is up.
        for (axis, value) in [point[0], point[1], -point[2]].into_iter().enumerate() {
            let value = f64::from(value) / 1000.0;
            found[axis] = [found[axis][0].min(value), found[axis][1].max(value)];
        }
    }
    found
}

/// Whether every edge of a solid is shared by two triangles, each way
/// once: closed, with no seam.
fn closed(solid: &daudio_core::enclosure::solid::Solid) -> bool {
    let mut edges: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for [a, b, c] in &solid.triangles {
        for (from, to) in [(a, b), (b, c), (c, a)] {
            *edges.entry((*from, *to)).or_default() += 1;
        }
    }
    edges
        .iter()
        .all(|((from, to), count)| *count == 1 && edges.get(&(*to, *from)) == Some(&1))
}

#[test]
fn each_knob_is_the_size_its_sheet_says_and_goes_only_on_a_shaft_it_fits() {
    use daudio_core::enclosure::hardware::{self, Form, KNOBS, SHAFTS};
    let (circuit, catalogue, found) = overdrive_box();
    let change = |from: &Enclosure, op: Value| {
        let op: EnclosureOp = serde_json::from_value(op).unwrap();
        from.changed_by(&circuit, None, &catalogue, &op)
    };
    let knob_of = |of: &Enclosure| {
        of.model(None, 0)
            .unwrap()
            .solids
            .into_iter()
            .find(|solid| solid.name == "RV1" && solid.role == "knob")
            .unwrap()
    };
    let rv1 = found
        .items
        .iter()
        .find(|item| item.what == "RV1")
        .unwrap()
        .at
        .map(|length| f64::from(length) / 1000.0);

    // The catalogue's figures, as it writes them: A, B and C in inches.
    // Davies Molding's catalog 56, pages 26 (Instrument), 27 (Pointer)
    // and 29 (Skirted).
    let sheets = [
        (
            "davies-1900",
            inches(0.0, 1.0, 2.0),
            inches(0.0, 5.0, 8.0),
            inches(0.0, 15.0, 32.0),
        ),
        (
            "davies-1510",
            inches(0.0, 3.0, 4.0),
            inches(0.0, 9.0, 16.0),
            inches(0.0, 13.0, 32.0),
        ),
        (
            "davies-1400",
            inches(0.0, 27.0, 32.0),
            inches(0.0, 13.0, 32.0),
            inches(0.0, 11.0, 32.0),
        ),
        (
            "davies-1470",
            inches(1.0, 1.0, 8.0),
            inches(0.0, 1.0, 2.0),
            inches(0.0, 7.0, 16.0),
        ),
        (
            "davies-1910",
            inches(0.0, 3.0, 4.0),
            inches(0.0, 1.0, 2.0),
            inches(0.0, 17.0, 32.0),
        ),
    ];
    // Every knob that names a sheet is held to it here, and no other is
    // said to be a maker's.
    let with_sheet: Vec<&str> = KNOBS
        .iter()
        .filter(|knob| knob.sheet.is_some())
        .map(|knob| knob.name)
        .collect();
    assert_eq!(
        with_sheet,
        sheets.iter().map(|(name, ..)| *name).collect::<Vec<_>>()
    );
    // A micrometre's rounding at each end.
    let near = |a: f64, b: f64| (a - b).abs() < 0.0025;
    for (name, a, b, c) in sheets {
        let knob = hardware::knob(name).unwrap();
        // Each has a quarter-inch hole: it goes on the round 6.35 mm
        // shaft with nothing to say.
        assert!(near(f64::from(knob.hole) / 1000.0, 6.35), "{name}");
        let (fitted, did) = change(
            &found,
            json!({ "op": "knob", "what": "RV1", "knob": name, "shaft": "round-6.35" }),
        )
        .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(
            did,
            format!("RV1 has the `{name}` knob on its round-6.35 shaft")
        );
        let solid = knob_of(&fitted);
        assert!(closed(&solid), "{name}");
        let [across, along, out] = extents(&solid);
        // Its height is the sheet's B.
        assert!(near(out[1] - out[0], b), "{name}: {out:?}");
        match knob.form {
            // A round one is A wide at its foot, and C at its top where
            // it is narrowest but for the edge taken off it.
            Form::Round => {
                assert!(near(across[1] - across[0], a) && near(along[1] - along[0], a));
                let top = f64::from(knob.third) / 1000.0;
                assert!(near(top, c), "{name}");
            }
            // A skirted one is A wide at its skirt, and its body C.
            Form::Skirted => {
                assert!(near(across[1] - across[0], a) && near(along[1] - along[0], a));
                assert!(near(f64::from(knob.third) / 1000.0, c), "{name}");
            }
            // One with a pointer is A long, and its back C behind the
            // middle of its shaft.
            Form::Pointer | Form::Bar => {
                assert!(near(along[1] - along[0], a), "{name}: {along:?}");
                assert!(near(along[1] - rv1[1], c), "{name}: {along:?}");
                assert!(across[1] - across[0] < a, "{name}");
            }
        }
        // What it sweeps as it is turned is what the checks take it for.
        let item = fitted.items.iter().find(|item| item.what == "RV1").unwrap();
        let reach = f64::from(item.outside().unwrap().size[0]) / 2000.0;
        let swept = match knob.form {
            Form::Round | Form::Skirted => a / 2.0,
            Form::Pointer | Form::Bar => c.max(a - c),
        };
        assert!(near(reach, swept), "{name}: {reach}");
    }
    // The shafts are the potentiometer's sheet's: 6 mm round, flatted to
    // 4.5 mm and knurled, and 6.35 mm round.
    let shafts: Vec<(&str, i32, Option<i32>, bool)> = SHAFTS
        .iter()
        .map(|shaft| (shaft.name, shaft.across, shaft.flat, shaft.knurled))
        .collect();
    assert_eq!(
        shafts,
        [
            ("round-6", 6_000, None, false),
            ("flat-6", 6_000, Some(4_500), false),
            ("knurled-6", 6_000, None, true),
            ("round-6.35", 6_350, None, false),
        ]
    );

    // A knob of ours has a 6 mm hole: it does not go on the wider shaft.
    let refused = change(
        &found,
        json!({ "op": "knob", "what": "RV1", "knob": "chicken-head", "shaft": "round-6.35" }),
    )
    .unwrap_err();
    assert_eq!(
        refused,
        "RV1: `chicken-head` has a hole of 6 mm and the round-6.35 shaft is 6.35 mm across: it \
         does not go on"
    );
    // None that is held by a set screw goes on the knurled one.
    for knob in &KNOBS {
        let refused = change(
            &found,
            json!({ "op": "knob", "what": "RV1", "knob": knob.name, "shaft": "knurled-6" }),
        )
        .unwrap_err();
        assert!(refused.contains("knurled and slotted"), "{refused}");
    }
    // The shaft may be changed under a knob only to one it goes on.
    let (on_flat, _) = change(
        &found,
        json!({ "op": "knob", "what": "RV1", "knob": "chicken-head", "shaft": "flat-6" }),
    )
    .unwrap();
    assert!(
        change(
            &on_flat,
            json!({ "op": "knob", "what": "RV1", "shaft": "round-6.35" })
        )
        .is_err()
    );
    // A quarter-inch hole on the 6 mm shaft goes on, and what is to be
    // known of it is said: in the answer, and with the check.
    let (loose, did) = change(
        &found,
        json!({ "op": "knob", "what": "RV1", "knob": "davies-1900" }),
    )
    .unwrap();
    assert_eq!(
        did,
        "RV1 has the `davies-1900` knob on its round-6 shaft: its hole of 6.35 mm is 0.35 mm \
          wider than the round-6 shaft: the set screw takes that up, and the knob sits that much \
          off its middle"
    );
    let check = loose.check(&circuit, None, &catalogue);
    assert_eq!(
        check
            .notes
            .iter()
            .filter(|note| note.starts_with("the `davies-1900` knob: its hole of 6.35 mm"))
            .count(),
        1
    );
    // A name that is no knob or no shaft is refused with the names
    // there are; a knob is a control's; and nothing said is refused.
    let unknown = change(
        &found,
        json!({ "op": "knob", "what": "RV1", "knob": "round" }),
    )
    .unwrap_err();
    assert!(unknown.starts_with("`round` is not a knob; there are: plain, davies-1900,"));
    let unknown = change(&found, json!({ "op": "knob", "what": "RV1", "shaft": "d" })).unwrap_err();
    assert!(unknown.starts_with("`d` is not a shaft; there are: round-6, flat-6,"));
    assert_eq!(
        change(
            &found,
            json!({ "op": "knob", "what": "in", "knob": "plain" })
        )
        .unwrap_err(),
        "in is a jack: a knob goes on a control's shaft"
    );
    assert!(change(&found, json!({ "op": "knob", "what": "RV1" })).is_err());
    // `none` is the plain one again, and nothing is written of it.
    let (back, did) = change(
        &loose,
        json!({ "op": "knob", "what": "RV1", "knob": "none" }),
    )
    .unwrap();
    assert_eq!(did, "RV1 has a plain knob on its round-6 shaft");
    assert_eq!(back.to_json(), found.to_json());
    // Moved, a control keeps its knob.
    let (moved, _) = change(
        &loose,
        json!({ "op": "place", "what": "RV1", "panel": "top", "at": [20000, 30000] }),
    )
    .unwrap();
    assert_eq!(
        moved
            .items
            .iter()
            .find(|item| item.what == "RV1")
            .unwrap()
            .knob
            .as_deref(),
        Some("davies-1900")
    );

    // A knob too large for where its control is is in its neighbour's
    // way, and said to be: nothing about choosing one is refused for it.
    let (large, _) = change(
        &found,
        json!({ "op": "knob", "what": "RV1", "knob": "davies-1470" }),
    )
    .unwrap();
    let before = found.check(&circuit, None, &catalogue).faults;
    let after = large.check(&circuit, None, &catalogue).faults;
    let new: Vec<&String> = after
        .iter()
        .filter(|fault| !before.contains(fault))
        .collect();
    assert!(
        new.iter().any(|fault| fault.contains("RV1's knob")),
        "{new:?}"
    );

    // What is chosen is a line to buy, by its maker's number; a control
    // with none chosen is the plain line as before.
    let two = made(
        &circuit,
        None,
        &catalogue,
        &found,
        json!([
            { "op": "knob", "what": "RV1", "knob": "davies-1900" },
            { "op": "knob", "what": "RV2", "knob": "davies-1900" },
        ]),
    );
    let lines: Vec<(String, String, u32)> = two
        .hardware()
        .into_iter()
        .filter(|line| line.id.starts_with("knob"))
        .map(|line| (line.id, line.description, line.quantity))
        .collect();
    assert_eq!(
        lines,
        [
            (
                "knob-davies-1900".to_owned(),
                "Davies Molding 1900 knob, 12.7 mm across and 15.875 mm tall, for a shaft of \
                 6.35 mm"
                    .to_owned(),
                2
            ),
            ("knob".to_owned(), "knob for a 6 mm shaft".to_owned(), 1),
        ]
    );
    // The list a command gives names every knob and shaft, and each
    // sheet with its day.
    let text = hardware::text();
    for knob in &KNOBS {
        assert!(
            text.contains(&format!("  {}: ", knob.name)),
            "{}",
            knob.name
        );
    }
    assert!(text.contains("from Davies Molding, catalog 56: 1510, Pointer, page 27"));
    assert!(text.contains("read 2026-12-27"));
    assert!(text.contains("goes on: round-6, flat-6\n"));
    assert!(text.contains("goes on: round-6, flat-6, round-6.35\n"));
}

#[test]
fn the_overdrives_picture_shows_three_different_knobs_and_real_shapes() {
    use daudio_core::enclosure::shade::{LOOKS, Look, shade};
    let (circuit, catalogue, found) = overdrive_box();
    let dressed = made(
        &circuit,
        None,
        &catalogue,
        &found,
        json!([
            { "op": "knob", "what": "RV1", "knob": "davies-1900" },
            { "op": "knob", "what": "RV2", "knob": "davies-1400" },
            { "op": "knob", "what": "RV3", "knob": "chicken-head" },
        ]),
    );
    let model = dressed.model(None, 0).unwrap();
    // Every solid of what is on the panels is closed, the hollow of a
    // jack's bush and the lean of a switch's bat with them.
    for solid in model.solids.iter().filter(|solid| solid.what.is_some()) {
        assert!(closed(solid), "{} {}", solid.name, solid.role);
    }
    // Seen from straight above, each knob coloured by itself and
    // everything else left dark: the three are three sizes in the
    // picture, each as much of it as its outline is of the top.
    let from_above = Look {
        orbit: LOOKS.iter().find(|(name, _)| *name == "top").unwrap().1,
        ..Look::default()
    };
    let paint = |solid: &daudio_core::enclosure::solid::Solid| {
        let colour = match (solid.role, solid.name.as_str()) {
            ("knob", "RV1") => [255, 0, 0],
            ("knob", "RV2") => [0, 255, 0],
            ("knob", "RV3") => [0, 0, 255],
            _ => [0, 0, 0],
        };
        daudio_core::enclosure::shade::Surface { colour, shine: 0.0 }
    };
    let picture = shade(&model, &from_above, [300, 400], &paint, [0, 0, 0], &[]);
    let seen = |channel: usize| {
        picture
            .chunks(4)
            .filter(|point| {
                point[channel] > 60 && (0..3).all(|other| other == channel || point[other] < 30)
            })
            .count() as f64
    };
    // What each covers of its panel: the area of its widest ring.
    let covers = |what: &str| {
        let item = dressed.items.iter().find(|item| item.what == what).unwrap();
        let rings = item.fitted().unwrap().rings(item.at);
        let outline = &rings[0].0;
        let mut twice = 0.0;
        for (index, [u, v]) in outline.iter().enumerate() {
            let [nu, nv] = outline[(index + 1) % outline.len()];
            twice += f64::from(*u) * f64::from(nv) - f64::from(nu) * f64::from(*v);
        }
        twice.abs() / 2.0
    };
    let (one, two, three) = (seen(0), seen(1), seen(2));
    assert!(
        one > 100.0 && two > 100.0 && three > 100.0,
        "{one} {two} {three}"
    );
    for (pair, (a, b)) in [(("RV1", "RV2"), (one, two)), (("RV2", "RV3"), (two, three))] {
        let drawn = a / b;
        let made = covers(pair.0) / covers(pair.1);
        assert!(
            (drawn / made - 1.0).abs() < 0.12,
            "{pair:?}: {drawn} in the picture, {made} as made"
        );
    }
    // And they are three shapes: how long each is drawn for its width
    // is its own outline's, round, with a nose, and a bar.
    let drawn = |channel: usize| {
        let (mut across, mut along) = ([usize::MAX, 0], [usize::MAX, 0]);
        for (index, point) in picture.chunks(4).enumerate() {
            if point[channel] > 60 && (0..3).all(|other| other == channel || point[other] < 30) {
                let (x, y) = (index % 300, index / 300);
                across = [across[0].min(x), across[1].max(x)];
                along = [along[0].min(y), along[1].max(y)];
            }
        }
        (along[1] - along[0] + 1) as f64 / (across[1] - across[0] + 1) as f64
    };
    let made = |what: &str| {
        let item = dressed.items.iter().find(|item| item.what == what).unwrap();
        let rings = item.fitted().unwrap().rings(item.at);
        let span = |axis: usize| {
            let of = rings[0].0.iter().map(|corner| corner[axis]);
            f64::from(of.clone().max().unwrap() - of.min().unwrap())
        };
        span(1) / span(0)
    };
    let shapes: Vec<f64> = [("RV1", 0), ("RV2", 1), ("RV3", 2)]
        .into_iter()
        .map(|(what, channel)| {
            let (seen, is) = (drawn(channel), made(what));
            assert!(
                (seen / is - 1.0).abs() < 0.1,
                "{what}: {seen} drawn, {is} made"
            );
            is
        })
        .collect();
    assert!(
        (shapes[0] - 1.0).abs() < 0.01,
        "a round one is as long as wide"
    );
    assert!(
        shapes[1] > shapes[0] + 0.15 && shapes[2] > shapes[1] + 0.15,
        "{shapes:?}"
    );
}

/// "A dark teal box with a cream wave pattern and art-deco lettering",
/// by operations alone: it passes the check, lies on the solid, is
/// written for a printer, and is clear of every hole.
#[test]
fn artwork_from_a_description_is_laid_out_clear_of_every_hole() {
    use daudio_core::enclosure::art::{
        Drawn, LEAST_LINE, PATTERNS, PROCESSES, Process, least, text_wide,
    };
    use daudio_core::enclosure::letters;
    let (circuit, catalogue, found) = overdrive_box();
    let change = |from: &Enclosure, op: Value| {
        let op: EnclosureOp = serde_json::from_value(op).unwrap();
        from.changed_by(&circuit, None, &catalogue, &op)
    };
    // The overdrive's stored box has artwork already: off with it.
    let ids: Vec<String> = found.artwork.marks.iter().map(|m| m.id.clone()).collect();
    let bare = if ids.is_empty() {
        found.clone()
    } else {
        change(&found, json!({ "op": "unart", "ids": ids }))
            .unwrap()
            .0
    };
    let teal = made(
        &circuit,
        None,
        &catalogue,
        &bare,
        json!([
            { "op": "art_palette", "name": "teal", "colour": "#0F4C4C" },
            { "op": "art_palette", "name": "cream", "colour": "#F2E8C9" },
            { "op": "art_colours", "colour": "teal", "ink": "cream" },
            { "op": "art_first", "title": "OVERDRIVE", "font": "deco" },
            { "op": "art", "id": "waves", "panel": "top", "colour": "cream", "mark":
              { "kind": "pattern", "pattern": "waves", "pitch": 5000, "weight": 500,
                "seed": 3, "clear": 1500 } },
        ]),
    );
    // What was written is colours: a name is the operations' to read.
    assert_eq!(teal.artwork.colour.as_deref(), Some("#0f4c4c"));
    assert_eq!(teal.artwork.ink.as_deref(), Some("#f2e8c9"));
    // The pattern went under the lettering though it came last.
    assert_eq!(teal.artwork.marks[0].id, "waves");
    assert_eq!(teal.artwork.marks[0].colour.as_deref(), Some("#f2e8c9"));

    // It passes the check: nothing of the artwork is wrong.
    let check = teal.check(&circuit, None, &catalogue);
    let wrong: Vec<&String> = check
        .faults
        .iter()
        .filter(|fault| {
            fault.contains("mark") || fault.contains("pattern") || fault.contains("letters")
        })
        .collect();
    assert_eq!(wrong, Vec::<&String>::new());

    // Clear of every hole. A mark that is no ground: what it takes of
    // the panel is outside what covers each thing and outside each hole.
    let top: Vec<&daudio_core::enclosure::Item> = teal
        .items
        .iter()
        .filter(|item| item.panel == "top")
        .collect();
    assert!(top.len() >= 5);
    let mut lettered = 0;
    for mark in teal
        .artwork
        .marks
        .iter()
        .filter(|mark| !mark.mark.is_ground())
    {
        let boxes: Vec<[i32; 4]> = match &mark.mark {
            // A scale is a ring round its own control, held below.
            Drawn::Scale { .. } => continue,
            _ => vec![teal.mark_bounds(mark).unwrap()],
        };
        for item in &top {
            let reach = f64::from(item.cover().max(item.drill())) / 2.0;
            for [l, t, r, b] in &boxes {
                let near = [item.at[0].clamp(*l, *r), item.at[1].clamp(*t, *b)];
                let away = f64::from(near[0] - item.at[0]).hypot(f64::from(near[1] - item.at[1]));
                assert!(away >= reach, "{} is {away} from {}", mark.id, item.what);
            }
        }
        if let Drawn::Text {
            font, text, height, ..
        } = &mark.mark
        {
            assert_eq!(font.as_deref(), Some("deco"), "{}", mark.id);
            // And it is as wide as its strokes are, not guessed.
            let [l, _, r, _] = boxes[0];
            // Halved about its middle, so to the micrometre.
            assert!((r - l - letters::width(text, *height)).abs() <= 1);
            assert_eq!(
                letters::width(text, *height),
                text_wide(text, *height, Some("deco"))
            );
            lettered += 1;
        }
    }
    assert_eq!(lettered, 4, "three names and a title");
    // Every hole of the top: the bushes', and the potentiometers' tabs'.
    let holes: Vec<([f64; 2], f64, String)> = top
        .iter()
        .flat_map(|item| item.openings())
        .map(|hole| {
            (
                [f64::from(hole.at[0]), f64::from(hole.at[1])],
                f64::from(hole.drill) / 2.0,
                hole.what,
            )
        })
        .collect();
    assert_eq!(holes.len(), 8, "five bushes and three tabs");
    // No word's box reaches into one.
    for mark in &teal.artwork.marks {
        if let Drawn::Text { .. } = &mark.mark {
            let [l, t, r, b] = teal.mark_bounds(mark).unwrap().map(f64::from);
            for (at, reach, what) in &holes {
                let away = (at[0].clamp(l, r) - at[0]).hypot(at[1].clamp(t, b) - at[1]);
                assert!(away > *reach, "{} over {what}'s hole", mark.id);
            }
        }
    }
    // A scale's ticks begin outside its own knob, and each tick that is
    // drawn is clear of every hole: the one at nine o'clock, where the
    // tab's hole is, is not drawn, and that is said.
    let mut drawn = 0;
    for mark in &teal.artwork.marks {
        if let Drawn::Scale { what, radius, .. } = &mark.mark {
            let control = top.iter().find(|item| &item.what == what).unwrap();
            assert!(*radius >= control.cover() / 2, "{}", mark.id);
            let ticks = teal.scale_ticks(mark);
            assert_eq!(ticks.len(), 11);
            let out = ticks.iter().filter(|tick| tick.is_none()).count();
            // RV3's tick at three o'clock is by RV2's tab's hole too.
            assert_eq!(out, if what == "RV3" { 2 } else { 1 }, "{}", mark.id);
            assert!(ticks[2].is_none(), "nine o'clock is the third of eleven");
            for (a, b) in ticks.into_iter().flatten() {
                for (at, reach, what) in &holes {
                    // Along the tick, a point each tenth of it.
                    for part in 0..=10 {
                        let part = f64::from(part) / 10.0;
                        let x = f64::from(a[0]) + part * f64::from(b[0] - a[0]);
                        let y = f64::from(a[1]) + part * f64::from(b[1] - a[1]);
                        // Its own width is 0.3 mm.
                        assert!(
                            (x - at[0]).hypot(y - at[1]) > reach + 150.0,
                            "a tick of {} over {what}'s hole",
                            mark.id
                        );
                    }
                }
                drawn += 1;
            }
            // What is written out has just those ticks.
            let svg = teal.mark_svg(mark, "#f2e8c9");
            let path = svg
                .split("<path d=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap();
            assert_eq!(path.matches('M').count(), 11 - out, "{}", mark.id);
        }
    }
    assert_eq!(drawn, 29);
    assert!(
        check.notes.contains(
            &"the scale `scale-RV1` is drawn without 1 of its 11 ticks, which would lie on a hole"
                .to_owned()
        ),
        "{:?}",
        check.notes
    );
    // The pattern: its file masks it away from everything on the top by
    // its `clear`, each thing by a circle as wide as what covers it and
    // 1.5 mm more, and from each word by a box.
    let layer = teal.art_layer("top").unwrap();
    let mask = layer
        .split("<mask id=\"clear-waves-f2e8c9\"")
        .nth(1)
        .unwrap()
        .split("</mask>")
        .next()
        .unwrap();
    let circles = attributes(mask, "circle", &["cx", "cy", "r"]);
    for item in &top {
        let reach = f64::from(item.cover().max(item.drill())) / 2000.0 + 1.5;
        let at = [
            f64::from(item.at[0]) / 1000.0,
            f64::from(item.at[1]) / 1000.0,
        ];
        assert!(
            circles.iter().any(|circle| (circle[0] - at[0]).abs() < 1e-6
                && (circle[1] - at[1]).abs() < 1e-6
                && circle[2] >= reach - 1e-6),
            "{} at {at:?} with {reach}: {circles:?}",
            item.what
        );
    }
    // And each hole by one as wide as it and 1.5 mm more: the tabs' too.
    for (at, reach, what) in &holes {
        assert!(
            circles
                .iter()
                .any(|circle| (circle[0] - at[0] / 1000.0).abs() < 1e-6
                    && (circle[1] - at[1] / 1000.0).abs() < 1e-6
                    && circle[2] >= reach / 1000.0 + 1.5 - 1e-6),
            "{what}'s hole at {at:?}"
        );
    }
    assert!(attributes(mask, "rect", &["x", "y", "width", "height"]).len() >= 5);
    // And the waves themselves are one path of lines, as wide as said.
    let waves = layer.split("</mask>").nth(2).unwrap();
    assert!(waves.starts_with("<g mask=\"url(#clear-waves-f2e8c9)\"><path d=\"M"));
    assert!(waves.contains("stroke=\"#f2e8c9\" stroke-width=\"0.5\""));
    // The lettering is paths: no word is left to a font.
    assert!(!layer.contains("<text") || layer.matches("<text").count() == 6);
    assert!(layer.contains("stroke-linecap=\"round\""));

    // It lies on the solid, and is written for each way of printing.
    let model = teal.model(None, 0).unwrap();
    assert_eq!(model.colour, Some([0x0f, 0x4c, 0x4c]));
    assert_eq!(model.art.len(), 1);
    assert_eq!(model.art[0].svg, layer);
    for (name, process, _) in PROCESSES {
        let sheet = teal.art_sheet("top", process).unwrap();
        assert!(sheet.svg.contains("id=\"drill\""), "{name}");
        // Nothing of this design is too fine for it, or left out.
        let fine: Vec<String> = teal
            .art_fine(process)
            .into_iter()
            .filter(|line| !line.starts_with("words in the computer's own letters"))
            .collect();
        match process {
            // The deco names are 2.5 mm tall with strokes of 0.225 mm,
            // and the scales' figures 1.8 mm: under what etching and a
            // screen are taken to hold, and said.
            Process::Etch | Process::Screen => {
                assert!(
                    fine.iter().all(|line| line.contains("is taken to hold")),
                    "{fine:?}"
                );
                assert!(!fine.is_empty(), "{name}");
            }
            _ => assert_eq!(fine, Vec::<String>::new(), "{name}"),
        }
        assert!(least(process)[0] >= LEAST_LINE);
    }
    // One ink, one film for a screen.
    let screen = teal.art_sheet("top", Process::Screen).unwrap().svg;
    assert!(screen.contains("<g id=\"screen-1-f2e8c9\"") && !screen.contains("screen-2"));

    // The same design is the same bytes, chance and all; another seed
    // is other waves.
    assert_eq!(teal.art_layer("top"), teal.clone().art_layer("top"));
    let (other, _) = change(
        &teal,
        json!({ "op": "art", "id": "waves", "panel": "top", "colour": "cream", "mark":
          { "kind": "pattern", "pattern": "waves", "pitch": 5000, "weight": 500,
            "seed": 4, "clear": 1500 } }),
    )
    .unwrap();
    assert_ne!(other.art_layer("top"), teal.art_layer("top"));
    // Both schemas name the patterns and the letterings there are.
    for (file, at) in [
        ("../schema/enclosure.schema.json", "/$defs/drawn/oneOf"),
        ("../schema/enclosure-op.schema.json", "/oneOf"),
    ] {
        let schema: Value =
            serde_json::from_str(&fs::read_to_string(fixtures().join(file)).unwrap()).unwrap();
        let kinds = if at == "/oneOf" {
            let art = schema["oneOf"]
                .as_array()
                .unwrap()
                .iter()
                .find(|op| op["properties"]["op"]["const"] == "art")
                .unwrap();
            art["properties"]["mark"]["oneOf"].clone()
        } else {
            schema.pointer(at).unwrap().clone()
        };
        let of = |kind: &str, field: &str| -> Vec<String> {
            kinds
                .as_array()
                .unwrap()
                .iter()
                .find(|known| known["properties"]["kind"]["const"] == kind)
                .unwrap()["properties"][field]["enum"]
                .as_array()
                .unwrap()
                .iter()
                .map(|name| name.as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(
            of("pattern", "pattern"),
            PATTERNS.map(|(name, _)| name),
            "{file}"
        );
        assert_eq!(
            of("text", "font"),
            letters::FONTS.map(|(name, _)| name),
            "{file}"
        );
    }
    // Every pattern there is draws, and stays in its count.
    for (name, _) in PATTERNS {
        let (drawn, said) = change(
            &teal,
            json!({ "op": "art", "id": "waves", "panel": "top", "mark":
              { "kind": "pattern", "pattern": name, "pitch": 4000, "weight": 400, "seed": 1 } }),
        )
        .unwrap();
        assert_eq!(said, "the pattern `waves` on the top is changed", "{name}");
        let layer = drawn.art_layer("top").unwrap();
        assert!(
            layer.len() > 2_000 && layer.len() < 600_000,
            "{name}: {}",
            layer.len()
        );
    }

    // What cannot be made is said.
    // Without `clear`, cream words on cream waves are not to be read.
    let (under, _) = change(
        &teal,
        json!({ "op": "art", "id": "waves", "panel": "top", "colour": "cream", "mark":
          { "kind": "pattern", "pattern": "waves", "pitch": 5000, "weight": 500 } }),
    )
    .unwrap();
    let mut faults = Vec::new();
    under.art_check(&mut faults, &mut Vec::new());
    assert!(
        faults.contains(
            &"the mark `title` is #f2e8c9 and the pattern `waves` of #f2e8c9 runs under it: too \
              alike to be read; give the pattern a `clear`"
                .to_owned()
        ),
        "{faults:?}"
    );
    // Too fine a pattern, a ground over the words, words too alike to a
    // gradient's end.
    for (ops, said) in [
        (
            json!([{ "op": "art", "id": "waves", "panel": "top", "mark":
              { "kind": "pattern", "pattern": "stripes", "pitch": 300, "weight": 100 } }]),
            "the pattern `waves` is drawn 0.1 mm wide: under 0.15 mm, too thin to print",
        ),
        (
            json!([{ "op": "art_order", "id": "waves", "to": "front" }]),
            "the pattern `waves` lies over scale-RV1, name-RV1, scale-RV2, name-RV2, scale-RV3, \
             name-RV3, title: put it under them (`art_order`, to the back)",
        ),
        (
            json!([{ "op": "art", "id": "fade", "panel": "top", "colour": "teal", "mark":
              { "kind": "gradient", "to": "cream" } }]),
            "the mark `title` is #f2e8c9 on the gradient `fade` where it is #f2e8c9: too alike \
             to be read",
        ),
    ] {
        let tried = made(&circuit, None, &catalogue, &teal, ops);
        let mut faults = Vec::new();
        tried.art_check(&mut faults, &mut Vec::new());
        assert!(faults.contains(&said.to_owned()), "{said}\n{faults:?}");
    }
    // A gradient is printed in colour or not at all: it is left out of
    // what is etched, and said to be.
    let faded = made(
        &circuit,
        None,
        &catalogue,
        &teal,
        json!([{ "op": "art", "id": "fade", "panel": "top", "colour": "teal", "mark":
          { "kind": "gradient", "to": "#083030", "turn": 90 } }]),
    );
    assert_eq!(faded.artwork.marks[0].id, "fade");
    assert!(
        faded
            .art_layer("top")
            .unwrap()
            .contains("<linearGradient id=\"fade-fade\"")
    );
    assert!(
        !faded
            .art_sheet("top", Process::Etch)
            .unwrap()
            .svg
            .contains("linearGradient")
    );
    assert!(
        faded
            .art_sheet("top", Process::Uv)
            .unwrap()
            .svg
            .contains("linearGradient")
    );
    assert!(faded.art_fine(Process::Etch).contains(
        &"the gradient `fade` cannot be made by etch, and is left out of its file".to_owned()
    ));

    // The palette: a name given another colour takes with it all that
    // was the old one.
    let (sand, said) = change(
        &teal,
        json!({ "op": "art_palette", "name": "cream", "colour": "#e8d8a0" }),
    )
    .unwrap();
    assert_eq!(
        said,
        "`cream` is #e8d8a0, where it was #f2e8c9: 2 of the artwork's colours changed with it"
    );
    assert_eq!(sand.artwork.ink.as_deref(), Some("#e8d8a0"));
    assert_eq!(sand.artwork.marks[0].colour.as_deref(), Some("#e8d8a0"));

    // Kept by a name, changed, compared, and taken again.
    let kept = made(
        &circuit,
        None,
        &catalogue,
        &teal,
        json!([
            { "op": "art_keep", "name": "teal-waves" },
            { "op": "art_palette", "name": "cream", "colour": "#e8d8a0" },
            { "op": "unart", "ids": ["title"] },
            { "op": "art", "id": "rule", "panel": "top", "mark":
              { "kind": "line", "from": [8000, 70000], "to": [57000, 70000], "width": 400 } },
        ]),
    );
    assert_eq!(
        kept.art_differs(Some("teal-waves"), None).unwrap(),
        [
            "the ink: #f2e8c9 in `teal-waves`, #e8d8a0 in the box's",
            "the palettes differ: `teal-waves` has 2, the box's has 2",
            "differs: the pattern `waves`",
            "only in `teal-waves`: the text `title` on the top",
            "only in the box's: the line `rule` on the top",
        ]
    );
    assert_eq!(kept.art_differs(None, None).unwrap(), Vec::<String>::new());
    assert_eq!(
        kept.art_differs(Some("plain"), None).unwrap_err(),
        "no artwork is kept as `plain`; there are: teal-waves"
    );
    assert_eq!(
        kept.with_variant("teal-waves").unwrap().artwork,
        teal.artwork
    );
    let (back, said) = change(&kept, json!({ "op": "art_take", "name": "teal-waves" })).unwrap();
    assert_eq!(
        said,
        "the box has the artwork kept as `teal-waves`; the one it had was kept under no name, \
         and is gone"
    );
    assert_eq!(back.artwork, teal.artwork);
    // It is written and read back with what it keeps.
    let read = Enclosure::from_json(&kept.to_json()).unwrap();
    assert_eq!(read, kept);
    // The lettering has what a pedal's words need, and says what it has
    // not.
    assert_eq!(
        letters::unwritten("OVERDRIVE Gain 0-10 +9V!"),
        Vec::<char>::new()
    );
    assert_eq!(letters::unwritten("Größe"), ['ö', 'ß']);
    assert_eq!(
        change(
            &teal,
            json!({ "op": "art", "id": "word", "panel": "top", "mark":
              { "kind": "text", "at": [33000, 70000], "text": "Größe", "height": 3000, "font": "deco" } }),
        )
        .unwrap_err(),
        "the `deco` lettering has no `ö`, `ß`: `word` cannot be written in it"
    );
}

/// A painting: a drawing over a whole panel under everything else, its
/// parts worked on by name, one sheet wrapped over the sides, and the
/// brief kept with it.
#[test]
fn a_painting_covers_a_panel_and_is_worked_on_in_parts() {
    use daudio_core::enclosure::art::Drawn;
    use daudio_core::enclosure::paint;
    let (circuit, catalogue, found) = overdrive_box();
    let change = |from: &Enclosure, op: Value| {
        let op: EnclosureOp = serde_json::from_value(op).unwrap();
        from.changed_by(&circuit, None, &catalogue, &op)
    };
    let read = paint::read(
        r##"<svg viewBox="0 0 65.5 121.2">
          <g id="sky"><rect width="65.5" height="121.2" fill="#c8102e"/></g>
          <g id="face"><circle cx="32.75" cy="70" r="14" fill="#ff8a1c" stroke="#170a12"
            stroke-width="0.8"/><path d="M28 80L37 80" stroke="#170a12" stroke-width="0.6"/></g>
        </svg>"##,
    )
    .unwrap();
    assert!(read.left.is_empty());
    let shapes = serde_json::to_value(&read.shapes).unwrap();
    let painting = json!({ "op": "art", "id": "head", "panel": "top", "mark": {
        "kind": "painting", "view": read.view, "shapes": shapes, "source": "head.svg" } });
    let (painted, said) = change(&found, painting.clone()).unwrap();
    assert_eq!(said, "the painting `head` is on the top, under the rest");
    // Under what was there, the box's words among it.
    assert_eq!(painted.artwork.marks[0].id, "head");
    assert!(painted.artwork.marks.len() > 1);
    assert_eq!(
        painted.parts_of("head"),
        [("sky".to_owned(), 1), ("face".to_owned(), 2)]
    );
    // What is written reads back as the same.
    assert_eq!(Enclosure::from_json(&painted.to_json()).unwrap(), painted);
    // It is drawn with its own colours, the whole sheet on the panel.
    let layer = painted.art_layer("top").unwrap();
    assert!(layer.contains("viewBox=\"0 0 65.5 121.2\""), "{layer}");
    assert!(layer.contains("fill=\"#ff8a1c\" stroke=\"#170a12\" stroke-width=\"0.8\""));
    // The check says what of it is under the things on the panel.
    let check = painted.check(&circuit, None, &catalogue);
    let under = check
        .notes
        .iter()
        .find(|note| note.starts_with("the painting `head` goes under"))
        .unwrap_or_else(|| panic!("{:?}", check.notes));
    assert!(under.contains("RV1, RV2, RV3, footswitch, lamp"), "{under}");
    assert!(under.contains("% of the top is not seen"), "{under}");
    // Given again, it is replaced whole and stays where it was.
    let (again, _) = change(&painted, painting).unwrap();
    assert_eq!(again, painted);

    // A part moved: so far on the panel is so far on the sheet.
    let (moved, said) = change(
        &painted,
        json!({ "op": "art_part", "id": "head", "part": "face", "by": [2000, -1000] }),
    )
    .unwrap();
    assert_eq!(
        said,
        "in the painting `head`: the part `face` is moved 2 mm across and -1 mm down"
    );
    let shape_of = |from: &Enclosure, part: &str| -> Vec<paint::Shape> {
        let Drawn::Painting { shapes, .. } = &from.artwork.marks[0].mark else {
            panic!("not a painting")
        };
        shapes
            .iter()
            .filter(|shape| shape.part.as_deref() == Some(part))
            .cloned()
            .collect()
    };
    let (before, after) = (shape_of(&painted, "face"), shape_of(&moved, "face"));
    assert_eq!(after[1].d, "M30 79L39 79");
    let (was, is) = (
        paint::bounds(&before[0].d).unwrap(),
        paint::bounds(&after[0].d).unwrap(),
    );
    assert!((is[0] - was[0] - 2.0).abs() < 0.011 && (is[1] - was[1] + 1.0).abs() < 0.011);
    assert_eq!(shape_of(&moved, "sky"), shape_of(&painted, "sky"));

    // Its colours changed: one for another, or all of them.
    let (recoloured, said) = change(
        &painted,
        json!({ "op": "art_part", "id": "head", "part": "face",
                "recolour": [["#ff8a1c", "#5b1e8c"]] }),
    )
    .unwrap();
    assert_eq!(
        said,
        "in the painting `head`: 1 of the colours of the part `face` are changed"
    );
    let face = shape_of(&recoloured, "face");
    assert_eq!(face[0].fill.as_deref(), Some("#5b1e8c"));
    assert_eq!(face[0].stroke.as_deref(), Some("#170a12"));
    let (all, _) = change(
        &painted,
        json!({ "op": "art_part", "id": "head", "part": "face", "recolour": [["all", "#ffffff"]] }),
    )
    .unwrap();
    assert!(shape_of(&all, "face").iter().all(|shape| {
        shape.fill.as_deref().is_none_or(|fill| fill == "#ffffff")
            && shape
                .stroke
                .as_deref()
                .is_none_or(|stroke| stroke == "#ffffff")
    }));

    // Drawn again, in its own place among the parts; a new part goes in
    // front; and a part is put behind the others, or taken out.
    let (redrawn, said) = change(
        &painted,
        json!({ "op": "art_part", "id": "head", "part": "sky", "shapes": [
            { "d": "M0 0L65.5 0L65.5 121.2L0 121.2Z", "fill": "#ec2b1f" },
            { "d": "M0 0L65.5 121.2", "stroke": "#c8102e", "width": 900 } ] }),
    )
    .unwrap();
    assert_eq!(
        said,
        "in the painting `head`: the part `sky` is drawn again: 2 shapes where there were 1"
    );
    assert_eq!(
        redrawn.parts_of("head"),
        [("sky".to_owned(), 2), ("face".to_owned(), 2)]
    );
    let (more, said) = change(
        &painted,
        json!({ "op": "art_part", "id": "head", "part": "plug", "shapes": [
            { "d": "M5 70L18 76", "stroke": "#22c7c0", "width": 2000 } ] }),
    )
    .unwrap();
    assert_eq!(
        said,
        "in the painting `head`: the part `plug` is new, 1 shapes, in front"
    );
    assert_eq!(more.parts_of("head").last().unwrap().0, "plug");
    let (behind, _) = change(
        &more,
        json!({ "op": "art_part", "id": "head", "part": "plug", "to": "back" }),
    )
    .unwrap();
    assert_eq!(behind.parts_of("head")[0].0, "plug");
    let (less, said) = change(
        &more,
        json!({ "op": "art_part", "id": "head", "part": "plug", "remove": true }),
    )
    .unwrap();
    assert_eq!(
        said,
        "in the painting `head`: the part `plug` is taken out, 1 shapes"
    );
    assert_eq!(less, painted);

    for (op, why) in [
        (
            json!({ "op": "art_part", "id": "head", "part": "nose", "by": [1000, 0] }),
            "the painting `head` has no part `nose`; it has: sky, face",
        ),
        (
            json!({ "op": "art_part", "id": "tail", "part": "face", "by": [1000, 0] }),
            "there is no painting `tail`; there are: head",
        ),
        (
            json!({ "op": "art_part", "id": "head", "part": "face" }),
            "say what to do with the part: `by`, `recolour`, `shapes`, `to` or `remove`",
        ),
        (
            json!({ "op": "art_part", "id": "head", "part": "face", "to": "middle" }),
            "a part goes to the `front` of the others or to the `back`: not `middle`",
        ),
        (
            json!({ "op": "art_part", "id": "head", "part": "face", "shapes": [
                { "d": "M0 0L1", "fill": "#ffffff" } ] }),
            "in the painting `head`: a shape's outline is not one",
        ),
        // A picture is brought in by the backend, which keeps its file.
        (
            json!({ "op": "art", "id": "photo", "panel": "top", "mark": { "kind": "image",
                "file": "0123456789abcdef.png", "pixels": [800, 1480], "source": "photo.png" } }),
            "the picture 0123456789abcdef.png is not in the project's `art/`: an image is \
             brought in with `daudio enclosure art image`",
        ),
        (
            json!({ "op": "art_brief", "dominant": "mauve" }),
            "`mauve` is no family of colour; there are: red, orange, yellow, green, cyan, \
             blue, purple, pink, black, white, grey",
        ),
        (
            json!({ "op": "art_brief" }),
            "say what was asked for: `said`, `subject`, `mood` or `dominant`",
        ),
    ] {
        assert_eq!(change(&painted, op.clone()).unwrap_err(), why, "{op}");
    }

    // The brief is kept with the design, piece by piece, and forgotten
    // the same way.
    let (briefed, said) = change(
        &painted,
        json!({ "op": "art_brief", "said": "a psychedelic box, dominant red", "dominant": "red" }),
    )
    .unwrap();
    assert_eq!(
        said,
        "the brief: what was said: a psychedelic box, dominant red; the dominant colour: red"
    );
    let (briefed, _) = change(
        &briefed,
        json!({ "op": "art_brief", "mood": "psychedelic" }),
    )
    .unwrap();
    let brief = briefed.artwork.brief.clone().unwrap();
    assert_eq!(brief.dominant.as_deref(), Some("red"));
    assert_eq!(brief.mood.as_deref(), Some("psychedelic"));
    assert_eq!(Enclosure::from_json(&briefed.to_json()).unwrap(), briefed);
    let (none, _) = change(
        &briefed,
        json!({ "op": "art_brief", "said": "none", "mood": "none", "dominant": "none" }),
    )
    .unwrap();
    assert_eq!(none.artwork.brief, None);

    // One sheet over the box unfolded about its top: 65.5 by 121.2 with
    // sides 39.8 deep is a sheet of 145.1 by 200.8, and each side shows
    // its own part of it, turned as it hangs from the top.
    let (wrapped, said) = change(
        &found,
        json!({ "op": "art_wrap", "id": "all", "over": ["top", "front", "back", "left", "right"],
                "view": [0, 0, 145_100, 200_800], "source": "wrap.svg", "shapes": [
                  { "part": "sky", "d": "M0 0L145.1 0L145.1 200.8L0 200.8Z", "fill": "#c8102e" } ] }),
    )
    .unwrap();
    assert_eq!(
        said,
        "one painting of 1 shapes wraps the box, under the rest: all-top, all-front, all-back, \
         all-left, all-right"
    );
    let side = |name: &str| -> ([i32; 4], i32) {
        let mark = wrapped
            .artwork
            .marks
            .iter()
            .find(|mark| mark.id == name)
            .unwrap();
        let Drawn::Painting { window, turn, .. } = &mark.mark else {
            panic!("not a painting")
        };
        (window.unwrap(), turn.unwrap_or(0))
    };
    assert_eq!(side("all-top"), ([39_800, 39_800, 65_500, 121_200], 0));
    assert_eq!(side("all-front"), ([39_800, 161_000, 65_500, 39_800], 0));
    assert_eq!(side("all-back"), ([39_800, 0, 65_500, 39_800], 180));
    assert_eq!(side("all-left"), ([0, 39_800, 39_800, 121_200], 270));
    assert_eq!(side("all-right"), ([105_300, 39_800, 39_800, 121_200], 90));
    // A part of a wrapped painting is worked on on every side at once.
    let (turned, said) = change(
        &wrapped,
        json!({ "op": "art_part", "id": "all", "part": "sky", "recolour": [["all", "#ec2b1f"]] }),
    )
    .unwrap();
    assert_eq!(
        said,
        "in the 5 sides of the painting `all`: 1 of the colours of the part `sky` are changed"
    );
    for mark in turned.artwork.marks.iter().take(5) {
        let Drawn::Painting { shapes, .. } = &mark.mark else {
            panic!("not a painting")
        };
        assert_eq!(shapes[0].fill.as_deref(), Some("#ec2b1f"), "{}", mark.id);
    }
    assert_eq!(
        change(
            &found,
            json!({ "op": "art_wrap", "id": "all", "over": ["top", "bottom"],
                    "view": [0, 0, 1000, 1000], "source": "w.svg",
                    "shapes": [{ "d": "M0 0L1 1", "stroke": "#ffffff", "width": 100 }] }),
        )
        .unwrap_err(),
        "a painting wraps the top, the front, the back, the left and the right: not the bottom"
    );
    // A painting is colour all over: not for a way that makes one ink.
    let fine = painted.art_fine(daudio_core::enclosure::art::Process::Etch);
    assert!(fine.iter().any(|said| said.contains("head")), "{fine:?}");
}

/// A box that is none of the program's own: an extrusion of a size made
/// up here, with three controls, a switch and a lamp on its top.
fn a_box_of_its_own() -> (Circuit, Vec<Part>, Enclosure) {
    let circuit = circuit("overdrive.json");
    let catalogue = parts::seed();
    let mut found = made(
        &circuit,
        None,
        &catalogue,
        &Enclosure::new(),
        json!([
            { "op": "shape", "kind": "extrusion", "size": [110000, 80000, 42000], "thickness": 2000 },
            { "op": "material", "id": "AL-EXTRUDED", "finish": "anodised" },
            { "op": "place", "what": "depth", "kind": "control", "panel": "top", "at": [25000, 28000] },
            { "op": "place", "what": "tone", "kind": "control", "panel": "top", "at": [55000, 28000] },
            { "op": "place", "what": "level", "kind": "control", "panel": "top", "at": [85000, 28000] },
            { "op": "place", "what": "mode", "kind": "switch", "panel": "top", "at": [55000, 60000] },
            { "op": "place", "what": "on", "kind": "lamp", "panel": "top", "at": [85000, 60000] },
            { "op": "place", "what": "out", "kind": "jack", "panel": "back", "at": [55000, 21000] },
            { "op": "art_colours", "colour": "#1d2a3a", "ink": "#f4ead2" },
        ]),
    );
    for name in [
        "00000000000000a1.png",
        "00000000000000a2.png",
        "00000000000000a3.png",
    ] {
        found
            .images
            .insert(name.to_owned(), std::sync::Arc::new(Vec::new()));
    }
    (circuit, catalogue, found)
}

fn candidate_of(panel: &str, file: &str, pixels: [u32; 2], by: &str) -> Value {
    json!({ "op": "art_candidate", "sides": [{ "panel": panel, "file": file, "pixels": pixels }],
        "by": by, "model": "a-model", "prompt": "a heron in reeds",
        "made": "2026-12-29T14:03:11Z" })
}

/// A picture a model made is kept beside the design and is on no panel
/// until it is chosen; choosing one puts it on its panel in place of the
/// one chosen before, taking it back leaves the panel as it was, and a
/// discarded candidate that is on the box stays on it.
#[test]
fn a_candidate_is_on_no_panel_until_it_is_chosen() {
    let (circuit, catalogue, found) = a_box_of_its_own();
    let change = |from: &Enclosure, list: Value| made(&circuit, None, &catalogue, from, list);
    let kept = change(
        &found,
        json!([
            candidate_of("top", "00000000000000a1.png", [1312, 960], "openai"),
            candidate_of("top", "00000000000000a2.png", [1300, 945], "bfl"),
        ]),
    );
    assert_eq!(
        kept.candidates
            .iter()
            .map(|one| one.id.as_str())
            .collect::<Vec<_>>(),
        ["g1", "g2"]
    );
    assert_eq!(kept.artwork.marks, found.artwork.marks);
    assert!(kept.candidates.iter().all(|one| !kept.is_chosen(one)));
    // 1312 pixels over 110 mm.
    let fine = kept.candidate_ppi(&kept.candidates[0].sides[0]).unwrap();
    assert!((fine - 1312.0 / (110.0 / 25.4)).abs() < 0.01, "{fine}");
    let text = kept.candidates_text();
    assert!(
        text.contains("g1: for the top, by openai (a-model), 2026-12-29T14:03:11Z; 1312 by 960 pixels, 303 to an inch on the top"),
        "{text}"
    );

    let file_on_top = |now: &Enclosure| -> Vec<String> {
        now.artwork
            .marks
            .iter()
            .filter(|mark| mark.id == "generated-top")
            .map(|mark| match &mark.mark {
                daudio_core::enclosure::art::Drawn::Image { file, .. } => file.clone(),
                other => panic!("not a picture: {other:?}"),
            })
            .collect()
    };
    let first = change(&kept, json!([{ "op": "art_choose", "id": "g1" }]));
    assert_eq!(file_on_top(&first), ["00000000000000a1.png"]);
    assert!(first.is_chosen(&first.candidates[0]));
    assert!(!first.is_chosen(&first.candidates[1]));
    assert_eq!(first.candidates, kept.candidates);
    // Another takes its place: one picture of a model's on a panel.
    let second = change(&first, json!([{ "op": "art_choose", "id": "g2" }]));
    assert_eq!(file_on_top(&second), ["00000000000000a2.png"]);
    assert!(second.is_chosen(&second.candidates[1]));
    // Back: the panel is as it was, and the candidate is still kept.
    let back = change(
        &second,
        json!([{ "op": "art_choose", "id": "g2", "back": true }]),
    );
    assert_eq!(back.artwork.marks, found.artwork.marks);
    assert_eq!(back.candidates, kept.candidates);
    // Discarded while on the box: its picture stays there.
    let gone = change(
        &second,
        json!([{ "op": "art_discard", "ids": ["g2", "g1"] }]),
    );
    assert!(gone.candidates.is_empty());
    assert_eq!(file_on_top(&gone), ["00000000000000a2.png"]);
    // A new one's name is one past the highest there is.
    let again = change(
        &change(&kept, json!([{ "op": "art_discard", "ids": ["g1"] }])),
        json!([candidate_of(
            "top",
            "00000000000000a3.png",
            [1300, 945],
            "bfl"
        )]),
    );
    assert_eq!(again.candidates[1].id, "g3");

    for (op, why) in [
        (
            json!({ "op": "art_choose", "id": "g9" }),
            "there is no candidate `g9`; there are: g1, g2",
        ),
        (
            json!({ "op": "art_choose", "id": "g1", "back": true }),
            "the candidate g1 is not the one on the box: there is nothing to take off",
        ),
        (
            candidate_of("top", "00000000000000ff.png", [10, 10], "bfl"),
            "the picture 00000000000000ff.png is not among the project's: a candidate is \
             kept by `daudio enclosure art generate`",
        ),
    ] {
        let op: EnclosureOp = serde_json::from_value(op).unwrap();
        let refused = kept
            .changed_by(&circuit, None, &catalogue, &op)
            .map(|(_, said)| said)
            .unwrap_err();
        assert_eq!(refused, why);
    }
}

/// A chosen picture is held to the checks like any other: one too
/// coarse for its panel is said to be.
#[test]
fn a_chosen_candidate_is_checked_like_any_picture() {
    let (circuit, catalogue, found) = a_box_of_its_own();
    let coarse = made(
        &circuit,
        None,
        &catalogue,
        &found,
        json!([
            candidate_of("top", "00000000000000a1.png", [440, 320], "openai"),
            { "op": "art_choose", "id": "g1" },
        ]),
    );
    let check = coarse.check(&circuit, None, &catalogue);
    let said = [
        check.faults.clone(),
        check.left.clone(),
        check.notes.clone(),
    ]
    .concat();
    assert!(
        said.iter().any(|line| line.starts_with(
            "the image `generated-top` comes to 102 pixels to an inch at full size: under"
        )),
        "{said:?}"
    );
}

/// What a model is asked says what the box is: the face and its size,
/// how the box is made and its colour, and each thing that stands on the
/// face with how wide it is and where, in parts of the face.
#[test]
fn the_prompt_is_built_from_the_box() {
    use daudio_core::enclosure::ask::Target;
    let (_, _, found) = a_box_of_its_own();
    let asked = found
        .asked(&Target::Panel("top".to_owned()), "a heron in reeds")
        .unwrap();
    assert_eq!(asked.size, [110_000, 80_000]);
    assert_eq!(asked.panels, ["top"]);
    for part in [
        "a heron in reeds",
        "110 mm by 80 mm, wider than tall",
        "anodised",
        "#1d2a3a",
        "a place 15 mm across for a control's knob, its middle 23 % across from the left and 35 % down from the top",
        "a place 10 mm across for a lamp's flange, its middle 77 % across from the left and 75 % down from the top",
        "No letters, words, figures or logos",
    ] {
        assert!(asked.prompt.contains(part), "{part}\n{}", asked.prompt);
    }
    // What is on another panel is none of this face's.
    assert!(!asked.prompt.contains("jack"), "{}", asked.prompt);
    // A wrap is the box unfolded about its top: the panels it has, on
    // one sheet.
    let wrap = found
        .asked(&Target::Wrap(Vec::new()), "a heron in reeds")
        .unwrap();
    assert_eq!(wrap.panels, ["top", "front", "back", "left", "right"]);
    assert_eq!(wrap.size, [110_000 + 2 * 42_000, 80_000 + 2 * 42_000]);
    let wrap = found
        .asked(
            &Target::Wrap(vec!["top".to_owned(), "front".to_owned()]),
            "a heron in reeds",
        )
        .unwrap();
    assert_eq!(wrap.size, [110_000, 80_000 + 42_000]);
    assert!(
        wrap.prompt
            .contains("the front is the part from 0 % to 100 % across and from 66 % to 100 % down"),
        "{}",
        wrap.prompt
    );
    // Nothing to say is nothing to send.
    assert_eq!(
        found
            .asked(&Target::Panel("top".to_owned()), " ")
            .unwrap_err(),
        "say what the picture is of: with --prompt, or keep a brief first (`daudio enclosure \
         art brief --said \"...\"`)"
    );
    assert!(
        found
            .asked(&Target::Panel("lid".to_owned()), "a heron")
            .is_err()
    );
}
/// A picture that is meant to run off its panel and to lie partly under
/// what is on it can be said to be one. Until it is said, being over the
/// edge and under a nut are faults, as of any mark; said, they are notes
/// of what is cut and hidden, the mark is cut at the panel's edge in
/// every drawing and file, and only nothing left to see is a fault.
#[test]
fn a_picture_that_may_be_cut_runs_over_the_edge_and_under_a_nut() {
    use daudio_core::enclosure::art::Process;
    let (circuit, catalogue, found) = overdrive_box();
    // The lamp in the bottom right corner, and a graphic over the
    // corner and the lamp: 30 mm square, 7.5 mm of it past each edge.
    let graphic = |at: [i32; 2], size: [i32; 2]| {
        json!({ "op": "art", "id": "corner", "panel": "top", "colour": "#e8a23d", "mark": {
            "kind": "graphic", "at": at, "size": size, "view": [0, 0, 24000, 36000],
            "paths": [BOLT], "source": "bolt.svg" } })
    };
    let boxed = made(
        &circuit,
        None,
        &catalogue,
        &found,
        json!([
            { "op": "place", "what": "lamp", "panel": "top", "at": [57000, 112000] },
            graphic([58000, 113700], [30000, 30000]),
        ]),
    );
    let of_it = |found: &Enclosure| {
        let check = found.check(&circuit, None, &catalogue);
        let about = |lines: Vec<String>| -> Vec<String> {
            lines
                .into_iter()
                .filter(|line| line.contains("`corner`"))
                .collect()
        };
        (about(check.faults), about(check.notes))
    };
    // Not said: the two faults there have always been.
    let (faults, notes) = of_it(&boxed);
    assert_eq!(
        faults,
        [
            "the mark `corner` is within 1.5 mm of the edge of the top, or over it",
            "the mark `corner` on the top is under lamp's flange"
        ]
    );
    assert!(notes.is_empty(), "{notes:?}");
    assert!(!boxed.to_json().contains("may_be_cut"));
    let whole = boxed.art_layer("top").unwrap();

    // Said: notes of what is cut and what is hidden, and no fault.
    let (cut, said) = boxed
        .changed_by(
            &circuit,
            None,
            &catalogue,
            &ops(json!([{ "op": "art_cut", "ids": ["corner"], "may": true }]))[0],
        )
        .unwrap();
    assert_eq!(
        said,
        "may be cut by the panel's edge and lie partly under what is on the panel: corner"
    );
    let (faults, notes) = of_it(&cut);
    assert!(faults.is_empty(), "{faults:?}");
    assert_eq!(
        notes,
        [
            "the mark `corner` runs over the right and bottom edges of the top and is cut \
             there: about 44 % of the rectangle it takes is off the panel",
            "the mark `corner` on the top goes under lamp's flange: about 15 % of the rectangle it \
             takes on the panel is not seen"
        ]
    );
    // It is written, and read again as it was; a file without the word
    // reads as before.
    let written = cut.to_json();
    assert!(written.contains("\"may_be_cut\": true"), "{written}");
    assert_eq!(Enclosure::from_json(&written).unwrap(), cut);
    // Drawn through a clip the size of the panel, which cuts it: on
    // the solid, in the panels' drawing, and in every file for whoever
    // prints or etches it; the other marks are as they were.
    let clip = |ink: &str| {
        format!(
            "<clipPath id=\"cut-corner-{ink}\"><rect width=\"65.5\" height=\"121.2\"/>\
             </clipPath><g clip-path=\"url(#cut-corner-{ink})\"><g transform="
        )
    };
    let own = clip("e8a23d");
    let layer = cut.art_layer("top").unwrap();
    assert_eq!(layer.matches(&own).count(), 1);
    assert_eq!(
        layer
            .replace(&own, "<g transform=")
            .replacen("</g></g></g></svg>", "</g></g></svg>", 1),
        whole
    );
    for process in [
        Process::Uv,
        Process::Etch,
        Process::Screen,
        Process::Waterslide,
        Process::WaterslideMirrored,
    ] {
        let file = cut.art_sheet("top", process).unwrap().svg;
        // In its own ink where the file is in colour, in black where it
        // is a film or what is etched, and under its ink too where a
        // printer lays white.
        let (inked, black) = match process {
            Process::Uv => (1, 1),
            Process::Etch | Process::Screen => (0, 1),
            _ => (1, 0),
        };
        assert_eq!(file.matches(&own).count(), inked, "{process:?}");
        assert_eq!(file.matches(&clip("000000")).count(), black, "{process:?}");
        assert!(
            !boxed
                .art_sheet("top", process)
                .unwrap()
                .svg
                .contains("clipPath")
        );
    }
    let drawing = daudio_core::enclosure::scene::drawing(
        &cut,
        &circuit,
        &catalogue,
        daudio_core::enclosure::scene::Seen::default(),
    );
    let piece = drawing
        .items
        .iter()
        .find(|item| item.key == "art:corner")
        .unwrap();
    assert!(
        piece.svg.contains("clip-path=\"url(#cut-corner-e8a23d)\""),
        "{}",
        piece.svg
    );

    // Laid again under the same name it is still such a picture; made a
    // kind that cannot be one, it is not.
    let (again, _) = cut
        .changed_by(
            &circuit,
            None,
            &catalogue,
            &ops(json!([graphic([58000, 113700], [28000, 28000])]))[0],
        )
        .unwrap();
    assert!(again.artwork.marks.iter().any(|mark| mark.may_be_cut));
    let line = json!({ "op": "art", "id": "corner", "panel": "top", "mark":
        { "kind": "line", "from": [43000, 100000], "to": [70000, 125000], "width": 400 } });
    let (lined, _) = cut
        .changed_by(&circuit, None, &catalogue, &ops(json!([line]))[0])
        .unwrap();
    assert!(!lined.artwork.marks.iter().any(|mark| mark.may_be_cut));
    assert_eq!(of_it(&lined).0.len(), 2);

    // Nothing of it left to see is still a fault: wholly under the
    // lamp, and wholly off the panel.
    let (hidden, _) = cut
        .changed_by(
            &circuit,
            None,
            &catalogue,
            &ops(json!([graphic([57000, 112000], [6000, 6000])]))[0],
        )
        .unwrap();
    assert_eq!(
        of_it(&hidden),
        (
            vec![
                "the mark `corner` on the top is wholly under lamp's flange: nothing of it is \
                 seen"
                    .to_owned()
            ],
            vec![]
        )
    );
    let (off, _) = cut
        .changed_by(
            &circuit,
            None,
            &catalogue,
            &ops(json!([graphic([80000, 60000], [10000, 10000])]))[0],
        )
        .unwrap();
    assert_eq!(
        of_it(&off).0,
        ["the mark `corner` is wholly off the top: nothing of it is seen"]
    );

    // Said no more, the faults are back; and letters, a scale, a line
    // and a ground cannot be said to be such a picture.
    let (back, said) = cut
        .changed_by(
            &circuit,
            None,
            &catalogue,
            &ops(json!([{ "op": "art_cut", "ids": ["corner"], "may": false }]))[0],
        )
        .unwrap();
    assert_eq!(
        said,
        "to be whole, clear of the edge and of what is on the panel: corner"
    );
    assert_eq!(back, boxed);
    for (id, kind) in [("title", "a text"), ("scale-RV1", "a scale")] {
        let refused = cut
            .changed_by(
                &circuit,
                None,
                &catalogue,
                &ops(json!([{ "op": "art_cut", "ids": [id], "may": true }]))[0],
            )
            .unwrap_err();
        assert_eq!(
            refused,
            format!(
                "the mark `{id}` is {kind}, which is not a picture that may be cut: a graphic \
                 is, and a rectangle or a circle that is filled"
            )
        );
    }
    // Written into a file by hand of a mark that cannot be one, the
    // file says so.
    let by_hand = written.replacen(
        "\"id\": \"title\",",
        "\"id\": \"title\",\n   \"may_be_cut\": true,",
        1,
    );
    assert_ne!(by_hand, written);
    assert_eq!(
        Enclosure::from_json(&by_hand).unwrap_err().to_string(),
        "the mark `title` is said to be a picture that may be cut, and a text is not one: a \
         graphic is, and a rectangle or a circle that is filled"
    );
}

/// A circuit of nothing much, for a chassis to be made round.
fn two_resistors() -> Circuit {
    Circuit::from_json(
        &json!({
            "format": 1,
            "components": [
                { "ref": "R1", "kind": "resistor", "value": "100k", "pins": { "1": "in", "2": "out" } },
                { "ref": "R2", "kind": "resistor", "value": "100k", "pins": { "1": "out", "2": "gnd" } },
            ],
            "nets": [{ "name": "gnd", "class": "ground" }],
            "ports": [
                { "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } },
                { "name": "out", "kind": "output", "net": "out",
                  "load": { "kind": "resistive", "resistance": "1M" } },
            ],
        })
        .to_string(),
    )
    .unwrap()
}

/// A chassis folded from sheet leaves a board the room under its top
/// that nothing on a panel reaches into; the check says whether a board
/// fits where it sits, and where it would where that is not said; and
/// the board is drawn where it sits.
#[test]
fn a_folded_chassis_gives_a_board_its_room_and_says_whether_it_fits() {
    use daudio_core::enclosure::scene::{Seen, board_under};
    let circuit = two_resistors();
    let chassis = made(
        &circuit,
        None,
        &[],
        &Enclosure::new(),
        json!([
            { "op": "shape", "kind": "folded", "size": [300000, 180000, 60000], "thickness": 1500 },
            { "op": "place", "what": "T1", "kind": "transformer", "panel": "top",
              "at": [250000, 90000], "size": [60000, 70000], "drill": 4000 },
            { "op": "place", "what": "in", "kind": "jack", "panel": "front", "at": [40000, 30000] },
            { "op": "place", "what": "level", "kind": "control", "panel": "top", "at": [120000, 90000],
              "behind": 25000 },
        ]),
    );
    // The deep control under the top parts the room in two, and the
    // jack reaches into the front of the smaller part: the larger is
    // from 1 mm past the control's body to 1 mm short of the right wall,
    // and from wall to wall the other way. The transformer stands on
    // the top and is in nobody's way under it.
    let room = chassis.board_room(None).unwrap();
    assert_eq!(room.at, [129_500, 2_500]);
    assert_eq!(room.size, [168_000, 175_000]);
    assert_eq!((room.under, room.tall), (10_700, 12_000));
    // A box with a thing wherever a board could be leaves none.
    let full = made(
        &circuit,
        None,
        &[],
        &chassis,
        json!([
            { "op": "place", "what": "block", "kind": "control", "panel": "top", "at": [150000, 90000],
              "size": [290000, 170000], "behind": 25000 },
        ]),
    );
    assert_eq!(full.board_room(None), None);

    let board = |wide: i32, long: i32| {
        let (board, _) = Board::started(&circuit, &[]).unwrap();
        board
            .changed_by(
                &serde_json::from_value::<Vec<daudio_core::board::BoardOp>>(json!([
                    { "op": "outline", "points": [[0, 0], [wide, 0], [wide, long], [0, long]] },
                ]))
                .unwrap(),
                &circuit,
                &[],
            )
            .unwrap()
            .0
    };
    let small = board(100_000, 60_000);
    let about_the_board = |check: &Check| -> (Vec<String>, Vec<String>, Vec<String>) {
        let of = |lines: &[String]| {
            lines
                .iter()
                .filter(|line| line.contains("board"))
                .cloned()
                .collect::<Vec<_>>()
        };
        (of(&check.left), of(&check.faults), of(&check.notes))
    };
    // Where the board sits is not said: the room is, and that it fits.
    assert_eq!(
        about_the_board(&chassis.check(&circuit, Some(&small), &[])),
        (
            vec![
                "where the board sits in the box is not said, so its fit is not checked. The \
                 largest room under the top that nothing on a panel reaches into is 168 mm by \
                 175 mm, 129.5 mm from the left and 2.5 mm from the back (for a board 10.7 mm \
                 under the top whose parts stand 12 mm from it, which are ours); the board, \
                 100 mm by 60 mm, fits in it: `board` with `at` 129.5, 2.5 puts it there"
                    .to_owned()
            ],
            vec![],
            vec![]
        )
    );
    let large = board(299_000, 100_000);
    assert!(
        about_the_board(&chassis.check(&circuit, Some(&large), &[])).0[0]
            .ends_with("the board, 299 mm by 100 mm, is larger than it")
    );
    // Put there, it fits, and that is said with how near a wall it is.
    let sat = made(
        &circuit,
        Some(&small),
        &[],
        &chassis,
        json!([{ "op": "board", "at": room.at }]),
    );
    assert_eq!(
        about_the_board(&sat.check(&circuit, Some(&small), &[])),
        (
            vec![],
            vec![],
            vec![
                "the board, 100 mm by 60 mm, fits where it sits, 129.5 mm from the left and \
                 2.5 mm from the back, 10.7 mm under the top with its parts taken to stand \
                 12 mm from it: it is clear of what is on the panels, and 1 mm from the back \
                 wall, the nearest, of which 1 mm is to be kept"
                    .to_owned()
            ]
        )
    );
    // Under the control it does not, and a board wider than the box
    // does not wherever it is; neither is then said to fit.
    let under_it = made(
        &circuit,
        Some(&small),
        &[],
        &chassis,
        json!([{ "op": "board", "at": [60000, 50000] }]),
    );
    assert_eq!(
        about_the_board(&under_it.check(&circuit, Some(&small), &[])),
        (
            vec![],
            vec!["level on the top is in the board's way".to_owned()],
            vec![]
        )
    );
    assert_eq!(
        about_the_board(&sat.check(&circuit, Some(&large), &[])),
        (
            vec![],
            vec![
                "the board, 299 mm by 100 mm, does not fit inside the walls with 1 mm to spare"
                    .to_owned()
            ],
            vec![]
        )
    );
    // The drawing has the board where it sits, with its size; and none
    // where the box does not say where that is.
    let drawn = board_under(&sat, Some(&small), Seen::default()).unwrap();
    assert_eq!(drawn.key, "board");
    assert!(
        drawn
            .svg
            .contains("points=\"129.5,2.5 229.5,2.5 229.5,62.5 129.5,62.5\""),
        "{}",
        drawn.svg
    );
    assert!(
        drawn
            .svg
            .contains(">the board, 100 by 60 mm, seen through the top</text>")
    );
    assert_eq!(drawn.bounds, [129.5, 2.5, 229.5, 62.5]);
    assert!(board_under(&chassis, Some(&small), Seen::default()).is_none());
    assert!(board_under(&sat, None, Seen::default()).is_none());

    // Two controls of the usual depth, which end above where the board
    // hangs: they are not in its way, and the room's answer and the
    // fit's both name them as not counted.
    let shallow = made(
        &circuit,
        Some(&small),
        &[],
        &chassis,
        json!([
            { "op": "place", "what": "tone", "kind": "control", "panel": "top", "at": [180000, 40000] },
            { "op": "place", "what": "gain", "kind": "control", "panel": "top", "at": [210000, 40000] },
        ]),
    );
    let room = shallow.board_room(None).unwrap();
    assert_eq!((room.at, room.size), ([129_500, 2_500], [168_000, 175_000]));
    let not_counted = "Not counted as in its way, since they end above a board 10.7 mm under \
                       the top: gain (reaches 9.1 mm), tone (reaches 9.1 mm); the board is taken \
                       to go under them, and the room their lugs and wires need is not checked";
    let left = about_the_board(&shallow.check(&circuit, Some(&small), &[])).0;
    assert!(
        left[0].ends_with(&format!(
            "fits in it: `board` with `at` 129.5, 2.5 puts it there. {not_counted}"
        )),
        "{left:?}"
    );
    // Put under them, the fit says so; put clear of them, it has
    // nothing to add.
    let fit = |at: [i32; 2]| -> String {
        let sat = made(
            &circuit,
            Some(&small),
            &[],
            &shallow,
            json!([{ "op": "board", "at": at }]),
        );
        let (left, faults, notes) = about_the_board(&sat.check(&circuit, Some(&small), &[]));
        assert_eq!((left, faults), (vec![], vec![]));
        notes[0].clone()
    };
    assert!(
        fit(room.at).ends_with(&format!("of which 1 mm is to be kept. {not_counted}")),
        "{}",
        fit(room.at)
    );
    assert!(
        fit([130_000, 100_000]).ends_with("of which 1 mm is to be kept"),
        "{}",
        fit([130_000, 100_000])
    );
}
