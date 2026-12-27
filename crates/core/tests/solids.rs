//! The enclosure as solids, held by readers that share nothing with
//! what wrote the files: an STL and a STEP file are read back to the
//! box's dimensions and to how many holes go through it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use daudio_core::board::Board;
use daudio_core::enclosure::Enclosure;
use daudio_core::enclosure::solid::step;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn enclosure(name: &str) -> Enclosure {
    Enclosure::from_json(&fs::read_to_string(fixtures().join("enclosures").join(name)).unwrap())
        .unwrap()
}

/// Triangles of points, each point as its three numbers' own text.
type Read = Vec<[[String; 3]; 3]>;

/// An STL file's triangles: every `vertex` line, three to a facet.
fn read_stl(text: &str) -> Read {
    let points: Vec<[String; 3]> = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("vertex "))
        .map(|rest| {
            let mut words = rest.split_whitespace().map(str::to_owned);
            [
                words.next().unwrap(),
                words.next().unwrap(),
                words.next().unwrap(),
            ]
        })
        .collect();
    assert_eq!(points.len() % 3, 0);
    assert_eq!(text.matches("facet normal").count() * 3, points.len());
    points
        .chunks(3)
        .map(|three| [three[0].clone(), three[1].clone(), three[2].clone()])
        .collect()
}

/// A STEP file's solids by name, each as the triangles of its faces:
/// `FACETED_BREP` to its `CLOSED_SHELL`, to each `FACE`, its bound, its
/// `POLY_LOOP` and the `CARTESIAN_POINT`s that names.
fn read_step(text: &str) -> BTreeMap<String, Read> {
    assert!(text.starts_with("ISO-10303-21;\nHEADER;\n"));
    assert!(text.ends_with("ENDSEC;\nEND-ISO-10303-21;\n"));
    let mut lines: BTreeMap<u32, (String, String)> = BTreeMap::new();
    for line in text.lines().filter(|line| line.starts_with('#')) {
        let (id, rest) = line[1..].split_once('=').unwrap();
        let rest = rest.strip_suffix(';').unwrap();
        let (kind, inner) = match rest.split_once('(') {
            Some((kind, inner)) => (kind, inner.strip_suffix(')').unwrap()),
            None => (rest, ""),
        };
        lines.insert(id.parse().unwrap(), (kind.to_owned(), inner.to_owned()));
    }
    let refs = |inner: &str| -> Vec<u32> {
        inner
            .split('#')
            .skip(1)
            .map(|rest| {
                rest.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
                    .parse()
                    .unwrap()
            })
            .collect()
    };
    let of = |id: u32, kind: &str| -> &str {
        let (found, inner) = &lines[&id];
        assert_eq!(found, kind, "#{id}");
        inner
    };
    let mut solids = BTreeMap::new();
    for (kind, inner) in lines.values() {
        if kind != "FACETED_BREP" {
            continue;
        }
        let name = inner.split('\'').nth(1).unwrap().to_owned();
        let shell = refs(inner)[0];
        let mut triangles = Read::new();
        for face in refs(of(shell, "CLOSED_SHELL")) {
            let bound = refs(of(face, "FACE"))[0];
            let ring = refs(of(bound, "FACE_OUTER_BOUND"))[0];
            let corners = refs(of(ring, "POLY_LOOP"));
            assert_eq!(corners.len(), 3);
            let point = |id: u32| -> [String; 3] {
                let inner = of(id, "CARTESIAN_POINT");
                let numbers = inner.split_once(",(").unwrap().1.trim_end_matches(')');
                let mut words = numbers.split(',').map(|word| {
                    // A real number is written with its point.
                    assert!(word.contains('.'), "{word}");
                    word.trim_end_matches('.').to_owned()
                });
                [
                    words.next().unwrap(),
                    words.next().unwrap(),
                    words.next().unwrap(),
                ]
            };
            triangles.push([point(corners[0]), point(corners[1]), point(corners[2])]);
        }
        solids.insert(name, triangles);
    }
    solids
}

/// What a closed surface comes to: its extent, its volume, and its
/// corners less its edges plus its faces, which is two for a ball and
/// two less for every hole through it. Every edge is walked once each
/// way, or it is not a closed surface that faces one way.
fn measure(read: &Read) -> ([f64; 3], [f64; 3], f64, i64) {
    let number = |text: &String| text.parse::<f64>().unwrap();
    let mut low = [f64::MAX; 3];
    let mut high = [f64::MIN; 3];
    let mut corners = BTreeSet::new();
    let mut walked: BTreeMap<(&[String; 3], &[String; 3]), u32> = BTreeMap::new();
    let mut volume = 0.0;
    for triangle in read {
        let p: Vec<[f64; 3]> = triangle
            .iter()
            .map(|point| [number(&point[0]), number(&point[1]), number(&point[2])])
            .collect();
        for point in &p {
            for axis in 0..3 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
        volume += (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
            - p[0][1] * (p[1][0] * p[2][2] - p[1][2] * p[2][0])
            + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
            / 6.0;
        for at in 0..3 {
            corners.insert(&triangle[at]);
            *walked
                .entry((&triangle[at], &triangle[(at + 1) % 3]))
                .or_default() += 1;
        }
    }
    for ((from, to), times) in &walked {
        assert_eq!(*times, 1, "{from:?} to {to:?}");
        assert_eq!(
            walked.get(&(*to, *from)),
            Some(&1),
            "{from:?} to {to:?} has no way back"
        );
    }
    let edges = walked.len() as i64 / 2;
    let euler = corners.len() as i64 - edges + read.len() as i64;
    (low, high, volume, euler)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn the_overdrives_box_reads_back_to_its_size_and_its_holes() {
    let found = enclosure("overdrive-125B.json");
    let board = Board::from_json(
        &fs::read_to_string(fixtures().join("boards/placed/overdrive-125B.json")).unwrap(),
    )
    .unwrap();
    let model = found.model(Some(&board), 0).unwrap();
    assert_eq!(model.left_out, Vec::<String>::new());
    assert_eq!(model.size, [65_500, 121_200, 39_800]);
    let solid = |name: &str| {
        model
            .solids
            .iter()
            .find(|solid| solid.name == name)
            .unwrap()
    };

    // The holes there are to drill: one for each control's bush and one
    // for its tab, the lamp, the footswitch, two jacks and the supply.
    let holes = found.openings().len() as i64;
    assert_eq!(holes, 3 * 2 + 1 + 1 + 3);

    let body = read_stl(&solid("body").stl("overdrive body"));
    let (low, high, volume, euler) = measure(&body);
    // The maker's box without its lid: 65.5 by 121.2 mm, and 2.9 mm of
    // floor with 35.3 mm of wall, 38.2 mm.
    assert!(
        near(low[0], 0.0) && near(low[1], 0.0) && near(low[2], 0.0),
        "{low:?}"
    );
    assert!(
        near(high[0], 65.5) && near(high[1], 121.2) && near(high[2], 38.2),
        "{high:?}"
    );
    // A box open on one side is a ball pushed in; every hole through a
    // wall is a handle: 2 - 2 * 11.
    assert_eq!(euler, 2 - 2 * holes);
    // Its metal: the block less the room inside, which is a frustum from
    // 60.21 by 115.91 at the floor to 62 by 117.7 at the rim, 35.3 high;
    // less what the holes take, which is small. By the prismoid's rule
    // with the middle section.
    let block = 65.5 * 121.2 * 38.2;
    let (a, b) = (60.21 * 115.91, 62.0 * 117.7);
    let middle = (60.21 + 62.0) / 2.0 * (115.91 + 117.7) / 2.0;
    let room = 35.3 / 6.0 * (a + 4.0 * middle + b);
    assert!(
        volume < block - room && volume > (block - room) * 0.97,
        "{volume}"
    );

    // The lid: the rest of the height, 1.6 mm, with its four screws'
    // holes of 4 mm, on centres of 55.5 by 110 mm.
    let lid = read_stl(&solid("lid").stl("overdrive lid"));
    let (low, high, volume, euler) = measure(&lid);
    assert!(
        near(low[2], 38.2) && near(high[2], 39.8),
        "{low:?} {high:?}"
    );
    assert!(near(high[0] - low[0], 65.5) && near(high[1] - low[1], 121.2));
    assert_eq!(euler, 2 - 2 * 4);
    let plate = 65.5 * 121.2 * 1.6;
    let drilled = 4.0 * std::f64::consts::PI * 2.0 * 2.0 * 1.6;
    assert!(
        (volume - (plate - drilled)).abs() < drilled * 0.05,
        "{volume}"
    );

    // STEP says the same solids, triangle for triangle.
    let text = step("overdrive", &[solid("body"), solid("lid")]);
    let read = read_step(&text);
    assert_eq!(read.keys().collect::<Vec<_>>(), ["body", "lid"]);
    let (low, high, _, euler) = measure(&read["body"]);
    assert!(
        near(low[0], 0.0) && near(high[0], 65.5) && near(high[1], 121.2) && near(high[2], 38.2)
    );
    assert_eq!(euler, 2 - 2 * holes);
    assert_eq!(read["body"].len(), body.len());
    let (_, _, _, euler) = measure(&read["lid"]);
    assert_eq!(euler, 2 - 2 * 4);
    // The same model is the same bytes, and nothing of the day or the
    // computer is in them.
    assert_eq!(text, step("overdrive", &[solid("body"), solid("lid")]));
    assert!(
        text.contains("\nFILE_NAME('overdrive.step','',(''),(''),'','','');\n"),
        "a date, an author or a program in the header"
    );
    assert!(!text.contains('/'), "a path");

    // Every other solid is closed and faces out too: the knobs, the
    // nuts, the jacks, the board, the bosses and the screws.
    for other in &model.solids {
        let (_, _, volume, _) = measure(&read_stl(&other.stl(&other.name)));
        assert!(volume > 0.0, "{}: {volume}", other.name);
    }
    // A control is its body, its washer, its nut, its bush with its shaft,
    // and its knob.
    for (name, count) in [("RV1", 5), ("board", 1), ("boss 4", 1), ("screw 4", 1)] {
        assert_eq!(
            model
                .solids
                .iter()
                .filter(|solid| solid.name == name)
                .count(),
            count,
            "{name}"
        );
    }
    // With the lid lifted off, it and its screws are that much lower.
    let open = found.model(Some(&board), 30_000).unwrap();
    let lifted = open
        .solids
        .iter()
        .find(|solid| solid.name == "lid")
        .unwrap();
    assert!(lifted.points.iter().all(|point| point[2] >= 68_200));
}

#[test]
fn the_tube_amplifiers_chassis_reads_back_too() {
    let found = enclosure("tube-amp-chassis.json");
    let model = found.model(None, 0).unwrap();
    assert_eq!(model.left_out, Vec::<String>::new());
    let body = model
        .solids
        .iter()
        .find(|solid| solid.name == "body")
        .unwrap();
    let (low, high, volume, euler) = measure(&read_stl(&body.stl("chassis")));
    assert!(
        near(low[0], 0.0) && near(high[0], 430.0) && near(high[1], 200.0) && near(high[2], 60.0)
    );
    // A tray open underneath, and every hole and cut-out through it.
    let holes = found.openings().len() as i64;
    assert_eq!(euler, 2 - 2 * holes);
    // 1.5 mm sheet: the top and four walls, less the holes.
    let sheet = 430.0 * 200.0 * 60.0 - 427.0 * 197.0 * 58.5;
    assert!(volume < sheet && volume > sheet * 0.95, "{volume}");
    assert!(model.solids.iter().any(|solid| solid.role == "glass"));
    assert!(model.solids.iter().any(|solid| solid.role == "iron"));
}

/// What is on the box goes into the files as it is drawn: read back by
/// the readers above, each piece is one closed surface, and a knob is
/// the size its maker's catalogue gives it.
#[test]
fn what_is_on_the_box_reads_back_closed_and_a_knob_at_its_sheets_size() {
    use daudio_core::enclosure::solid::{Solid, fitted, together};
    let mut found = enclosure("overdrive-125B.json");
    for item in &mut found.items {
        if item.what == "RV1" {
            item.knob = Some("davies-1470".to_owned());
            item.shaft = Some("round-6.35".to_owned());
        }
    }
    assert_eq!(found.problems(), Vec::<String>::new());
    let model = found.model(None, 0).unwrap();
    let pieces = fitted(&model);
    let all: Vec<&Solid> = pieces.iter().collect();
    assert!(pieces.len() > 20, "{}", pieces.len());

    // As STL, all of them in one file: so many closed surfaces, none
    // with a handle or a seam.
    let read = read_stl(&together("hardware", &all).stl("overdrive hardware"));
    let (_, _, volume, euler) = measure(&read);
    assert!(volume > 0.0);
    assert_eq!(euler, 2 * pieces.len() as i64);

    // As STEP, each by its name.
    let read = read_step(&step("overdrive", &all));
    assert_eq!(read.len(), pieces.len());
    for (name, solid) in &read {
        let (_, _, volume, euler) = measure(solid);
        assert!(volume > 0.0 && euler == 2, "{name}: {volume}, {euler}");
    }
    // Davies 1470, catalog 56, page 27: A 1 1/8 in long with its
    // pointer, B 1/2 in tall. It stands 3 mm off the top, which is ours.
    let (low, high, _, _) = measure(&read["RV1 knob 5"]);
    assert!(near(high[1] - low[1], 1.125 * 25.4), "{low:?} {high:?}");
    assert!(near(high[2] - low[2], 0.5 * 25.4), "{low:?} {high:?}");
    assert!(near(high[2], -3.0), "{high:?}");
}
