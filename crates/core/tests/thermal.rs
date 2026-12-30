//! Heat on the board and in the box: the two reference enclosures with
//! heat put into them, each answer worked out by hand here from the
//! box's size, its material's record and the films the network states.

use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::board::{Board, BoardOp, shipped};
use daudio_core::circuit::Circuit;
use daudio_core::enclosure::{Enclosure, EnclosureOp};
use daudio_core::heat::{Heat, HeatOp, Kept, PartHeat, SinkHeat};
use daudio_core::parts::{self, Part};
use daudio_core::thermal::{
    FILM_BOARD, FILM_INSIDE, FILM_OUTSIDE, FILM_VENT, TOUCH_METAL, TUBE_SHARE, Thermal,
    copper_near, derive,
};
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn circuit(name: &str) -> Circuit {
    let text = fs::read_to_string(fixtures().join("circuits").join(name)).unwrap();
    Circuit::from_json(&text).unwrap()
}

fn enclosure(name: &str) -> Enclosure {
    Enclosure::from_json(&fs::read_to_string(fixtures().join("enclosures").join(name)).unwrap())
        .unwrap()
}

/// The enclosure after these changes.
fn changed(circuit: &Circuit, from: &Enclosure, list: Value) -> Enclosure {
    let ops: Vec<EnclosureOp> = serde_json::from_value(list).unwrap();
    ops.iter().fold(from.clone(), |now, op| {
        now.changed_by(circuit, None, &parts::seed(), op).unwrap().0
    })
}

/// A device that dissipates, as the heat of the parts gives it.
fn part(reference: &str, chosen: &str, power: f64, sink: Option<&str>) -> PartHeat {
    PartHeat {
        reference: reference.to_owned(),
        kind: String::new(),
        part: chosen.to_owned(),
        rest: Some(power),
        under: None,
        power,
        allowed: None,
        junction: None,
        limit: None,
        case: None,
        sink: sink.map(str::to_owned),
        needs: None,
        share: None,
        state: "unknown",
        text: String::new(),
    }
}

/// The heat of these parts and `more` watts from all the others.
fn heat(parts: Vec<PartHeat>, more: f64) -> Heat {
    Heat {
        ambient: 25.0,
        under_signal: true,
        total: parts.iter().map(|part| part.power).sum::<f64>() + more,
        parts,
        sinks: Vec::new(),
        assumptions: Vec::new(),
    }
}

fn near(got: f64, expected: f64, within: f64) -> bool {
    (got - expected).abs() <= within
}

/// The film an outside surface radiates through, as the network takes
/// it: 4 e sigma T^3 at ten kelvin over a room at 25 °C.
fn radiated(emissivity: f64) -> f64 {
    4.0 * emissivity * 5.670_374e-8 * (25.0_f64 + 273.15 + 10.0).powi(3)
}

fn found(
    circuit: &Circuit,
    heat: &Heat,
    kept: &Kept,
    board: Option<&Board>,
    enclosure: &Enclosure,
) -> Thermal {
    derive(circuit, &parts::seed(), heat, kept, board, Some(enclosure)).unwrap()
}

/// The overdrive in its die-cast box, with 2 W in it: far more than it
/// dissipates, so that the figures are not lost in rounding.
#[test]
fn the_overdrive_in_its_die_cast_box_is_as_worked_out_by_hand() {
    let circuit = circuit("overdrive.json");
    let enclosure = enclosure("overdrive-125B.json");
    let got = found(
        &circuit,
        &heat(Vec::new(), 2.0),
        &Kept::default(),
        None,
        &enclosure,
    );
    let inside = got.enclosure.as_ref().unwrap();
    // A 125B is 65.5 by 121.2 by 39.8 mm (the maker's drawing): two of
    // each pair of faces.
    let area = 2.0 * (0.0655 * 0.1212 + 0.0655 * 0.0398 + 0.1212 * 0.0398);
    assert!(near(area, 0.030_738_52, 1e-8));
    // Powder coated: the record's emissivity with paint on it, 0.9.
    let outside = (FILM_OUTSIDE + radiated(0.9)) * area;
    let surface = 25.0 + 2.0 / outside;
    // The air gives the walls 5 W/m²K, and the heat crosses 1.75 mm of an
    // aluminium that carries 100 W/mK.
    let to_wall = 1.0 / (FILM_INSIDE * area) + 0.00175 / (100.0 * area);
    let air = surface + 2.0 * to_wall;
    assert!(
        near(inside.surface, surface, 1e-6),
        "{} for {surface}",
        inside.surface
    );
    assert!(near(inside.air, air, 1e-6), "{} for {air}", inside.air);
    // About 31 °C outside and 44 °C inside: a warm pedal, not a hot one.
    assert!(
        near(surface, 30.9, 0.1) && near(air, 43.9, 0.1),
        "{surface} {air}"
    );
    assert_eq!(inside.state, "fine");
    assert_eq!(inside.power, 2.0);
    assert!(!got.over());
    let text = got.text();
    assert!(
        text.starts_with(
            "in the box (AL-DIECAST, powder): 2.00 W of 2.00 W ends up inside it or in its \
             walls\n        the air inside is at 44 °C\nfine    the outside is at 31 °C\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("resting on:\n  the room's air is at 25 °C, and still\n"),
        "{text}"
    );

    // Warming up: its walls are 143 g of aluminium at 900 J/kgK, and
    // alone they would take 2.3 time constants of that on the film
    // outside to reach nine tenths. The air inside is too light to
    // matter.
    let material = parts::seed()
        .into_iter()
        .find(|part| part.id == "AL-DIECAST")
        .unwrap();
    let capacity = enclosure.grams(&material).unwrap() / 1000.0 * 900.0;
    let minutes = 10.0_f64.ln() * capacity / outside / 60.0;
    let warm_after = inside.warm_after.unwrap();
    // To a step of the run and the little the air adds.
    assert!(
        near(warm_after, minutes, 0.06 * minutes),
        "{warm_after} for {minutes}"
    );
    assert!(near(minutes, 14.6, 0.5), "{minutes}");
    let last = inside.warming.last().unwrap();
    assert!(
        last[0] > 2.0 * warm_after && near(last[1], surface, 0.1),
        "{last:?}"
    );
    assert!(
        inside
            .warming
            .windows(2)
            .all(|pair| pair[1][1] >= pair[0][1])
    );
}

/// Changing aluminium for plastic raises the temperature inside.
#[test]
fn changing_aluminium_for_plastic_raises_the_temperature_inside() {
    let circuit = circuit("overdrive.json");
    let aluminium = enclosure("overdrive-125B.json");
    let within = heat(Vec::new(), 2.0);
    let in_box = |list: Value| -> Thermal {
        let enclosure = changed(&circuit, &aluminium, list);
        found(&circuit, &within, &Kept::default(), None, &enclosure)
    };
    let metal = in_box(json!([{ "op": "material", "id": "AL-DIECAST", "finish": "powder" }]));
    let plastic =
        in_box(json!([{ "op": "material", "id": "PLASTIC-PRINTED", "finish": "painted" }]));
    let (metal, plastic) = (metal.enclosure.unwrap(), plastic.enclosure.unwrap());
    // Both radiate alike with paint on: the difference is the wall,
    // 1.75 mm of a plastic that carries 0.2 W/mK in place of 100.
    let area = 0.030_738_52;
    let more = 2.0 * (0.00175 / (0.2 * area) - 0.00175 / (100.0 * area));
    assert!(plastic.air > metal.air);
    assert!(
        near(plastic.air - metal.air, more, 1e-3),
        "{} for {more}",
        plastic.air - metal.air
    );
    assert!(near(plastic.surface, metal.surface, 1e-3));
    // It is not much through a thin wall; it is a great deal for a part
    // that uses the wall as its heatsink. A transistor of the catalogue,
    // 0.625 K/W from its junction to its case, fixed to the wall with
    // 5 W in it:
    let fixed: Kept = Kept::default()
        .changed_by(
            &circuit,
            &parts::seed(),
            &HeatOp::Fix {
                devices: vec!["Q1".to_owned()],
            },
        )
        .unwrap()
        .0;
    let power = heat(vec![part("Q1", "MJL3281A", 5.0, None)], 0.0);
    let of = |material: &str| -> (f64, f64) {
        let enclosure = changed(
            &circuit,
            &aluminium,
            json!([{ "op": "material", "id": material, "finish": "painted" }]),
        );
        let got = found(&circuit, &power, &fixed, None, &enclosure);
        assert_eq!(got.parts[0].into, "the enclosure's wall");
        (
            got.parts[0].temperature.unwrap(),
            got.enclosure.unwrap().surface,
        )
    };
    let (on_metal, surface) = of("AL-DIECAST");
    let (on_plastic, _) = of("PLASTIC-PRINTED");
    // By hand, on the aluminium: the washer's 0.5 K/W, its own
    // 0.625 K/W, and out through 1.75 mm of wall from a patch of 10 mm
    // radius to as far as the box's area reaches, ln(ro/ri) / (2 pi k t).
    let reach = (area / std::f64::consts::PI).sqrt();
    let spread = (reach / 0.01).ln() / (2.0 * std::f64::consts::PI * 100.0 * 0.00175);
    let expected = surface + 5.0 * (0.625 + 0.5 + spread);
    assert!(near(on_metal, expected, 1e-6), "{on_metal} for {expected}");
    // 39.8 °C on the surface, and 5 W through 1.125 + 2.085 K/W.
    assert!(near(on_metal, 55.9, 0.1), "{on_metal}");
    // On plastic the heat cannot spread: it is hundreds of kelvin, which
    // says only that it cannot be done.
    assert!(on_plastic > on_metal + 500.0, "{on_plastic}");
    // A device loose in the air inside is far hotter than one on the
    // metal wall: a TO-220 with 62.5 K/W to the air and 5 W in it rises
    // more than 300 K over that air.
    let loose_power = heat(vec![part("Q1", "MJE15032", 5.0, None)], 0.0);
    let loose = found(&circuit, &loose_power, &Kept::default(), None, &aluminium);
    assert_eq!(loose.parts[0].into, "the air inside");
    assert!(loose.parts[0].temperature.unwrap() > on_metal + 200.0);
    assert_eq!(loose.parts[0].state, "over");
    assert!(loose.over());
}

/// The tube amplifier in its folded steel chassis: its tubes stand
/// outside, a fifth of their heat reaching the chassis.
#[test]
fn the_tube_amplifier_in_its_steel_chassis_is_as_worked_out_by_hand() {
    let circuit = circuit("tube-amp.json");
    let enclosure = enclosure("tube-amp-chassis.json");
    // Two output tubes of 18 W each and 6 W in the resistors under the
    // chassis.
    let within = heat(
        vec![part("V4", "", 18.0, None), part("V5", "", 18.0, None)],
        6.0,
    );
    let got = found(&circuit, &within, &Kept::default(), None, &enclosure);
    let inside = got.enclosure.as_ref().unwrap();
    // A tray of 430 by 200 by 60 mm: its top and four flanges.
    let area = 0.43 * 0.2 + 2.0 * 0.43 * 0.06 + 2.0 * 0.2 * 0.06;
    assert!(near(area, 0.1616, 1e-9));
    let to_chassis = TUBE_SHARE * 36.0;
    assert!(
        near(inside.power, 6.0 + to_chassis, 1e-9),
        "{}",
        inside.power
    );
    // Powder coated steel: 0.9.
    let outside = (FILM_OUTSIDE + radiated(0.9)) * area;
    let surface = 25.0 + (6.0 + to_chassis) / outside;
    // Only the 6 W cross from the air to the steel, 1.5 mm at 50 W/mK.
    let air = surface + 6.0 * (1.0 / (FILM_INSIDE * area) + 0.0015 / (50.0 * area));
    assert!(
        near(inside.surface, surface, 1e-6),
        "{} for {surface}",
        inside.surface
    );
    assert!(near(inside.air, air, 1e-6), "{} for {air}", inside.air);
    assert!(
        near(surface, 32.4, 0.1) && near(air, 39.9, 0.1),
        "{surface} {air}"
    );
    for tube in ["V4", "V5"] {
        let warm = got
            .parts
            .iter()
            .find(|part| part.reference == tube)
            .unwrap();
        assert_eq!(warm.into, "the room, standing on the chassis outside it");
        assert_eq!(warm.temperature, None);
        assert_eq!(warm.state, "fine");
    }
    assert!(
        got.assumptions.iter().any(|said| said.starts_with(
            "a tube through a panel stands outside the box: a fifth of its heat is taken to \
             reach the chassis"
        )),
        "{:?}",
        got.assumptions
    );
    assert!(
        got.assumptions
            .iter()
            .any(|said| said.starts_with("the chassis is open underneath"))
    );

    // Bare steel radiates a third as well, and is warmer.
    let bare = changed(
        &circuit,
        &enclosure,
        json!([{ "op": "material", "id": "STEEL-SHEET", "finish": "bare" }]),
    );
    let bare = found(&circuit, &within, &Kept::default(), None, &bare)
        .enclosure
        .unwrap();
    let expected = 25.0 + (6.0 + to_chassis) / ((FILM_OUTSIDE + radiated(0.3)) * area);
    assert!(near(bare.surface, expected, 1e-6) && bare.surface > inside.surface + 3.0);

    // Ten times the heat under the chassis is too hot to touch.
    let hot = found(
        &circuit,
        &heat(Vec::new(), 75.0),
        &Kept::default(),
        None,
        &enclosure,
    );
    let hot_box = hot.enclosure.as_ref().unwrap();
    assert!(hot_box.surface > TOUCH_METAL);
    assert_eq!(hot_box.state, "over");
    assert!(hot.over());
    assert!(
        hot.text()
            .contains(": too hot to touch, which is 55 °C at most\n"),
        "{}",
        hot.text()
    );
}

#[test]
fn vents_and_a_heatsink_outside_cool_the_air_inside() {
    let circuit = circuit("overdrive.json");
    let closed = enclosure("overdrive-125B.json");
    let within = heat(Vec::new(), 2.0);
    let air = |enclosure: &Enclosure| {
        found(&circuit, &within, &Kept::default(), None, enclosure)
            .enclosure
            .unwrap()
            .air
    };
    // Fifteen holes of 4 mm in the bottom: 15 * pi * 2² = 188.5 mm².
    let vented = changed(
        &circuit,
        &closed,
        json!([{ "op": "place", "what": "vent", "kind": "vent", "panel": "bottom",
                 "at": [33000, 60000], "size": [40000, 20000], "pitch": 8000 }]),
    );
    let open = 15.0 * std::f64::consts::PI * 0.002 * 0.002;
    assert!(near(vented.vents(), open, 1e-12));
    // By hand: the air now has a second way out, half the vents carrying
    // 100 W/m²K, beside the way through the walls.
    let area = 0.030_738_52;
    let through = 1.0 / (FILM_INSIDE * area)
        + 0.00175 / (100.0 * area)
        + 1.0 / ((FILM_OUTSIDE + radiated(0.9)) * area);
    let by_vent = 1.0 / (FILM_VENT * open / 2.0);
    let expected = 25.0 + 2.0 * (through * by_vent) / (through + by_vent);
    assert!(
        near(air(&vented), expected, 1e-6),
        "{} for {expected}",
        air(&vented)
    );
    assert!(air(&vented) < air(&closed) - 1.0);

    // A device on a heatsink of 10 K/W: inside the box the sink warms
    // the air it stands in; outside it does not.
    let mut kept = Kept::default();
    for outside in [false, true] {
        kept = kept
            .changed_by(
                &circuit,
                &parts::seed(),
                &serde_json::from_value(json!({ "op": "sink", "name": "main", "devices": ["Q1"],
                    "rth": 10.0, "outside": outside }))
                .unwrap(),
            )
            .unwrap()
            .0;
        let mut power = heat(vec![part("Q1", "MJL3281A", 3.0, Some("main"))], 0.0);
        power.sinks.push(SinkHeat {
            name: "main".to_owned(),
            devices: vec!["Q1".to_owned()],
            power: 3.0,
            rth: Some(10.0),
            temperature: None,
            needed: None,
            for_device: None,
            candidates: Vec::new(),
            state: "unknown",
            text: String::new(),
        });
        let got = found(&circuit, &power, &kept, None, &closed);
        let junction = got.parts[0].temperature.unwrap();
        let inside = got.enclosure.unwrap();
        // From the junction to the sink: 0.625 K/W and the washer's 0.5.
        if outside {
            assert!(near(inside.air, 25.0, 1e-9), "{}", inside.air);
            assert!(
                near(junction, 25.0 + 3.0 * (10.0 + 0.625 + 0.5), 1e-9),
                "{junction}"
            );
        } else {
            assert!(
                near(inside.air, 25.0 + 3.0 * through, 1e-6),
                "{}",
                inside.air
            );
            assert!(
                near(junction, inside.air + 3.0 * (10.0 + 0.625 + 0.5), 1e-6),
                "{junction}"
            );
        }
    }
}

/// Copper about a part takes heat from it, and a via joins the copper
/// of the other face to a part that is soldered to one.
#[test]
fn copper_and_vias_cool_a_part_on_the_board() {
    // A resistor between two nets, on a board of 60 by 40 mm.
    let circuit = Circuit::from_json(
        &json!({
            "format": 1,
            "components": [
                { "ref": "R1", "kind": "resistor", "value": "10", "part": "R-MF-0.6W-1",
                  "pins": { "1": "in", "2": "gnd" } },
            ],
            "nets": [{ "name": "gnd", "class": "ground" }],
            "ports": [{ "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } }],
        })
        .to_string(),
    )
    .unwrap();
    let catalogue = parts::seed();
    let (mut board, _) = Board::started(&circuit, &catalogue).unwrap();
    // The same resistor soldered to the front only: its footprint with
    // no holes.
    let mut flat = shipped()
        .iter()
        .find(|footprint| footprint.name == board.parts[0].footprint)
        .unwrap()
        .clone();
    flat.name = "FLAT".to_owned();
    for pad in &mut flat.pads {
        pad.drill = 0;
    }
    board.footprints.push(flat);
    let ops = |list: Value| -> Vec<BoardOp> { serde_json::from_value(list).unwrap() };
    let (board, _) = board
        .changed_by(
            &ops(json!([
                { "op": "outline", "points": [[0, 0], [60000, 0], [60000, 40000], [0, 40000]] },
                { "op": "footprint", "ref": "R1", "footprint": "FLAT" },
                { "op": "place", "ref": "R1", "at": [30000, 20000] },
                // The wires' pads far from it: they are plated through.
                { "op": "place", "port": "in", "at": [3000, 3000] },
                { "op": "place", "pad": "gnd", "at": [57000, 37000] },
            ])),
            &circuit,
            &catalogue,
        )
        .unwrap();
    let copper = |board: &Board| copper_near(board, &circuit, &catalogue, &["R1"])["R1"];
    assert_eq!(copper(&board).area, 0.0);
    assert_eq!(copper(&board).vias, 0);
    let with = |board: &Board, list: Value| {
        board
            .changed_by(&ops(list), &circuit, &catalogue)
            .unwrap()
            .0
    };
    // The ground poured over the whole front: all of it within 10 mm of
    // the part, less its own pads, is its copper. A circle of 10 mm is
    // 314 mm²; the pads take some of it.
    let front = with(
        &board,
        json!([{ "op": "zone", "net": "gnd", "layer": "front" }]),
    );
    let on_front = copper(&front).area;
    assert!(on_front > 250.0 && on_front < 314.2, "{on_front}");
    // Poured on the back instead, nothing joins it to a part that is
    // soldered to the front...
    let back = with(
        &board,
        json!([{ "op": "zone", "net": "gnd", "layer": "back" }]),
    );
    assert_eq!(copper(&back).area, 0.0);
    // ...until a via does.
    let joined = with(
        &back,
        json!([{ "op": "via", "net": "gnd", "at": [34000, 24000] }]),
    );
    assert_eq!(copper(&joined).vias, 1);
    assert!(copper(&joined).area > 250.0, "{}", copper(&joined).area);
    // Both faces and a via: twice the copper.
    let both = with(
        &joined,
        json!([{ "op": "zone", "net": "gnd", "layer": "front" }]),
    );
    let on_both = copper(&both).area;
    assert!(on_both > 1.9 * on_front, "{on_both} for twice {on_front}");

    // What it does to the part: 0.5 W in a resistor rated 0.6 W to 70 °C
    // and nothing at 155 °C, so (155 - 70) / 0.6 = 141.7 K/W to the air.
    let power = heat(vec![part("R1", "R-MF-0.6W-1", 0.5, None)], 0.0);
    let on = |board: &Board| -> f64 {
        let got = derive(
            &circuit,
            &catalogue,
            &power,
            &Kept::default(),
            Some(board),
            None,
        )
        .unwrap();
        assert!(got.enclosure.is_none() && got.no_box.is_none());
        assert!(
            got.text().starts_with("on the board, in the room's air:\n"),
            "{}",
            got.text()
        );
        got.parts[0].temperature.unwrap()
    };
    let alone = 85.0 / 0.6;
    assert!(near(on(&board), 25.0 + 0.5 * alone, 1e-6), "{}", on(&board));
    // With the copper of both faces beside it, each square metre losing
    // 10 W/K: the two ways side by side.
    let by_copper = 1.0 / (FILM_BOARD * on_both * 1e-6);
    let expected = 25.0 + 0.5 * (alone * by_copper) / (alone + by_copper);
    assert!(
        near(on(&both), expected, 1e-6),
        "{} for {expected}",
        on(&both)
    );
    assert!(on(&both) < on(&front) && on(&front) < on(&board));
    assert!(
        on(&board) - on(&both) > 20.0,
        "{} and {}",
        on(&board),
        on(&both)
    );

    // Two parts that reach the same copper share it.
    let pair = Circuit::from_json(
        &json!({
            "format": 1,
            "components": [
                { "ref": "R1", "kind": "resistor", "value": "10", "pins": { "1": "in", "2": "gnd" } },
                { "ref": "R2", "kind": "resistor", "value": "10", "pins": { "1": "in", "2": "gnd" } },
            ],
            "nets": [{ "name": "gnd", "class": "ground" }],
            "ports": [{ "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } }],
        })
        .to_string(),
    )
    .unwrap();
    let (two, _) = Board::started(&pair, &catalogue).unwrap();
    let (two, _) = two
        .changed_by(
            &ops(json!([
                { "op": "outline", "points": [[0, 0], [60000, 0], [60000, 40000], [0, 40000]] },
                { "op": "place", "ref": "R1", "at": [30000, 18000] },
                { "op": "place", "ref": "R2", "at": [30000, 22000] },
                { "op": "place", "port": "in", "at": [3000, 3000] },
                { "op": "place", "pad": "gnd", "at": [57000, 37000] },
                { "op": "zone", "net": "gnd", "layer": "back" },
            ])),
            &pair,
            &catalogue,
        )
        .unwrap();
    let each = copper_near(&two, &pair, &catalogue, &["R1", "R2"]);
    let alone = copper_near(&two, &pair, &catalogue, &["R1"]);
    assert!(
        each["R1"].area < 0.7 * alone["R1"].area,
        "{each:?} {alone:?}"
    );
    assert!(near(each["R1"].area, each["R2"].area, 1.0));
}

#[test]
fn what_is_not_known_is_said_and_not_guessed() {
    let circuit = circuit("overdrive.json");
    let boxed = enclosure("overdrive-125B.json");
    let catalogue = parts::seed();
    // No board and no box: nothing to add to the parts alone.
    assert_eq!(
        derive(
            &circuit,
            &catalogue,
            &heat(Vec::new(), 1.0),
            &Kept::default(),
            None,
            None
        ),
        None
    );
    assert_eq!(
        derive(
            &circuit,
            &catalogue,
            &heat(Vec::new(), 1.0),
            &Kept::default(),
            None,
            Some(&Enclosure::new())
        ),
        None
    );
    // A box of no material.
    let bare = changed(&circuit, &boxed, json!([{ "op": "material" }]));
    let got = found(
        &circuit,
        &heat(Vec::new(), 1.0),
        &Kept::default(),
        None,
        &bare,
    );
    assert!(got.enclosure.is_none());
    assert_eq!(
        got.no_box.as_deref(),
        Some(
            "the box is of no material yet, so how warm it gets is not found: the parts are \
             taken to stand in the room's air"
        )
    );
    // A material whose record states too little.
    let mut thin: Vec<Part> = catalogue.clone();
    let record = thin
        .iter_mut()
        .find(|part| part.id == "AL-DIECAST")
        .unwrap();
    record.params.remove("emissivity_painted");
    record.params.remove("specific_heat");
    let got = derive(
        &circuit,
        &thin,
        &heat(Vec::new(), 2.0),
        &Kept::default(),
        None,
        Some(&boxed),
    )
    .unwrap();
    let inside = got.enclosure.as_ref().unwrap();
    // No radiation is counted: the film alone.
    assert!(near(
        inside.surface,
        25.0 + 2.0 / (FILM_OUTSIDE * 0.030_738_52),
        1e-3
    ));
    assert_eq!(inside.warm_after, None);
    for piece in [
        "states no emissivity for a powder surface",
        "states no `specific_heat`",
    ] {
        assert!(
            got.assumptions.iter().any(|said| said.contains(piece)),
            "no `{piece}`"
        );
    }
    record_less(&circuit, &boxed);
}

/// A part with no record warms the air and has no temperature of its
/// own; one too small for a node goes in with the rest.
fn record_less(circuit: &Circuit, boxed: &Enclosure) {
    let power = heat(
        vec![
            part("Q1", "", 0.5, None),
            part("Q2", "2N3904", 0.001, None),
            part("R1", "R-MF-0.6W-1", 0.2, None),
        ],
        0.0,
    );
    let got = found(circuit, &power, &Kept::default(), None, boxed);
    let names: Vec<&str> = got
        .parts
        .iter()
        .map(|part| part.reference.as_str())
        .collect();
    assert_eq!(names, ["R1", "Q1"]);
    let q1 = &got.parts[1];
    assert_eq!((q1.temperature, q1.state), (None, "unknown"));
    assert_eq!(
        q1.text,
        "Q1 puts 500 mW into the air inside; how warm it gets is not found: no part is chosen \
         for it"
    );
    // All 0.701 W are in the box all the same.
    let inside = got.enclosure.as_ref().unwrap();
    let alone = found(
        circuit,
        &heat(Vec::new(), 0.701),
        &Kept::default(),
        None,
        boxed,
    );
    assert!(near(inside.air, alone.enclosure.unwrap().air, 1e-9));
    // The resistor stands in that air, not the room's.
    let r1 = &got.parts[0];
    assert!(near(
        r1.temperature.unwrap(),
        inside.air + 0.2 * 85.0 / 0.6,
        1e-9
    ));
    assert_eq!(r1.limit, Some(155.0));
    assert_eq!(r1.state, "fine");
}

/// The heat of the parts on a board, as pieces over its drawing: the
/// mark every drawing gives a part.
#[test]
fn the_board_marks_the_heat_of_its_parts() {
    use daudio_core::board::scene::{Seen, Sheet, drawing, heat as marked, picture, picture_with};
    let circuit = circuit("overdrive.json");
    let catalogue = parts::seed();
    let board = Board::from_json(
        &fs::read_to_string(fixtures().join("boards/placed/overdrive-125B-routed.json")).unwrap(),
    )
    .unwrap();
    // A resistor that is fine, a transistor that is over, and one with
    // nothing on record.
    let power = heat(
        vec![
            part("R1", "R-MF-0.6W-1", 0.2, None),
            part("Q1", "2N3904", 1.0, None),
            part("Q2", "", 0.3, None),
        ],
        0.0,
    );
    let found = derive(
        &circuit,
        &catalogue,
        &power,
        &Kept::default(),
        Some(&board),
        None,
    )
    .unwrap();
    let marks = daudio_core::mark::marks(&circuit, &power, Some(&found), &Kept::default(), false);
    let pieces = marked(&board, &circuit, &catalogue, &marks, Seen::default());
    let keys: Vec<&str> = pieces.iter().map(|piece| piece.key.as_str()).collect();
    assert_eq!(keys, ["heat:R1", "heat:Q1", "heat:Q2"]);
    let of = |key: &str| pieces.iter().find(|piece| piece.key == key).unwrap();
    // Its step and its state are its classes, and everything said of it
    // its title.
    assert!(
        of("heat:Q1")
            .svg
            .starts_with("<g class=\"heat pcb b4 over\" data-key=\"heat:Q1\"><title>"),
        "{}",
        of("heat:Q1").svg
    );
    assert!(
        of("heat:Q1")
            .svg
            .contains("Q1 puts 1.00 W into the room's air and is at "),
        "{}",
        of("heat:Q1").svg
    );
    assert!(of("heat:R1").svg.contains("class=\"heat pcb b"));
    assert!(of("heat:R1").svg.contains(" fine\""));
    assert!(of("heat:Q2").svg.contains("class=\"heat pcb unknown\""));
    // What is over says so with a sign and a word and has two outlines;
    // what has no rating says that, with its watts.
    let q1 = marks.of("Q1").unwrap();
    assert!(
        q1.lines[0].starts_with("▲ over 1.00 W · "),
        "{:?}",
        q1.lines
    );
    assert!(q1.share.unwrap() > 1.0);
    assert_eq!(of("heat:Q1").svg.matches("class=\"edge\"").count(), 2);
    assert_eq!(of("heat:R1").svg.matches("class=\"edge\"").count(), 1);
    assert_eq!(marks.of("Q2").unwrap().lines, ["? 300 mW · no rating"]);
    // Q1 is judged twice, in room air by its record and as it is mounted
    // on this board, and the worse is shown: which that is, is on its
    // tag and in the text in the same words.
    let said = marks.text();
    let line = said
        .lines()
        .find(|line| line.starts_with("over    Q1 1.00 W, "))
        .unwrap_or_else(|| panic!("{said}"));
    let judged = &line[line.find("judged ").unwrap()..];
    assert!(
        ["judged in room air", "judged as mounted on this board"].contains(&judged),
        "{line}"
    );
    assert_eq!(q1.lines.last().unwrap(), judged);
    assert!(of("heat:Q1").svg.contains(&format!(">{judged}</text>")));
    assert!(said.starts_with(
        "as marked on the drawings, the worse for each part of in room air and as mounted:\n"
    ));
    // The temperature is written where there is one.
    let warm = found
        .parts
        .iter()
        .find(|part| part.reference == "Q1")
        .unwrap();
    let said = format!("{} °C of ", warm.temperature.unwrap().round());
    assert!(of("heat:Q1").svg.contains(&said), "{}", of("heat:Q1").svg);
    // Each mark is about its part: the piece the part is drawn as has
    // its middle inside it.
    let drawn = drawing(&board, &circuit, &catalogue, Seen::default());
    for (mark, part) in [("heat:Q1", "part:Q1"), ("heat:R1", "part:R1")] {
        let (mark, part) = (of(mark).bounds, drawn.item(part).unwrap().bounds);
        let middle = [(part[0] + part[2]) / 2.0, (part[1] + part[3]) / 2.0];
        assert!(
            middle[0] > mark[0]
                && middle[0] < mark[2]
                && middle[1] > mark[1]
                && middle[1] < mark[3],
            "{middle:?} is not in {mark:?}"
        );
    }
    // Seen from the back there is a mark for each all the same.
    let behind = marked(
        &board,
        &circuit,
        &catalogue,
        &marks,
        Seen {
            back: true,
            layers: None,
        },
    );
    assert_eq!(behind.len(), pieces.len());

    // A picture shows them only when they are laid over it, in the
    // steps' colours written out, with the legend under them.
    let sheet = Sheet {
        seen: Seen::default(),
        palette: daudio_core::scene::PAPER,
        title: None,
    };
    let plain = picture(&board, &circuit, &catalogue, &sheet);
    let warm = picture_with(
        &board,
        &circuit,
        &catalogue,
        &sheet,
        &pieces,
        Some(&marks),
        false,
    );
    assert!(!plain.svg.contains("data-key=\"heat:"));
    assert!(warm.svg.contains("data-key=\"heat:Q1\""));
    assert!(warm.svg.contains(".heat.pcb{display:inline}"));
    assert!(
        warm.svg.contains(".heat.pcb.b4{color:#c8281e}"),
        "the colour of what is over, on a white sheet"
    );
    assert!(!warm.svg.contains("var(--"));
    assert!(warm.svg.contains("data-key=\"heat:legend\""));
    assert!(warm.svg.contains("under 25 %"), "the scale is in the file");
    assert!(warm.svg.contains("air at 25 °C"), "and what it is for");
    assert!(
        warm.size[1] > plain.size[1],
        "the legend is under the board"
    );
}
