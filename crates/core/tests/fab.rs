//! What a maker is given, read back: the Gerber and drill files of the
//! routed overdrive are read by a reader written here, which shares
//! nothing with what wrote them, and the copper and the holes it finds
//! are held to the board's own. The KiCad file is read as the nested
//! lists it is and held to the board the same way.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::board::{Board, BoardOp, Copper, FabFile, Kind, MASK_BACK};
use daudio_core::circuit::Circuit;
use daudio_core::enclosure::{Enclosure, EnclosureOp};
use daudio_core::parts::{self, Part};
use serde_json::json;

mod read;
use read::{Drawn, Image, Sexp, drilled, sexp};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn circuit(name: &str) -> Circuit {
    let text = fs::read_to_string(fixtures().join("circuits").join(name)).unwrap();
    Circuit::from_json(&text).unwrap()
}

fn overdrive() -> (Board, Circuit, Vec<Part>) {
    let text =
        fs::read_to_string(fixtures().join("boards/placed/overdrive-125B-routed.json")).unwrap();
    (
        Board::from_json(&text).unwrap(),
        circuit("overdrive.json"),
        parts::seed(),
    )
}

fn file<'a>(files: &'a [FabFile], ending: &str) -> &'a str {
    &files
        .iter()
        .find(|file| file.ending == ending)
        .unwrap_or_else(|| panic!("no file {ending}"))
        .text
}

/// A place of the board, in micrometres with Y down, as a file's
/// millimetres with Y up from the outline's lower left.
fn in_file(board: &Board, p: [f64; 2]) -> [f64; 2] {
    let [left, _, _, bottom] = board.extent().unwrap();
    [
        (p[0] - f64::from(left)) / 1000.0,
        (f64::from(bottom) - p[1]) / 1000.0,
    ]
}

/// Holds an image to the copper a layer should have, at points all over
/// the board. `expected` says whether there is copper at a point, or
/// nothing where it is too near an edge of some copper to say.
fn held(board: &Board, image: &Image, expected: impl Fn([f64; 2]) -> Option<bool>) -> [usize; 2] {
    let [left, top, right, bottom] = board.extent().unwrap();
    let mut seen = [0, 0];
    let mut y = f64::from(top) + 137.0;
    while y < f64::from(bottom) {
        let mut x = f64::from(left) + 119.0;
        while x < f64::from(right) {
            if let Some(wanted) = expected([x, y]) {
                assert_eq!(
                    image.copper_at(in_file(board, [x, y])),
                    wanted,
                    "{} at {x}, {y}",
                    image.function
                );
                seen[usize::from(wanted)] += 1;
            }
            x += 211.0;
        }
        y += 197.0;
    }
    seen
}

/// Whether the board's own copper is at a point of a layer; nothing
/// within a few micrometres of an edge.
fn own(copper: &[Copper], bit: u8, grown: f64, p: [f64; 2]) -> Option<bool> {
    let nearest = copper
        .iter()
        .filter(|piece| piece.layers & bit != 0)
        .map(|piece| piece.away(p) - grown)
        .fold(f64::INFINITY, f64::min);
    (nearest.abs() > 3.0).then_some(nearest < 0.0)
}

#[test]
fn the_overdrives_gerber_and_drill_files_read_back_to_the_same_copper_and_holes() {
    let (board, circuit, catalogue) = overdrive();
    let files = board.fabrication(&circuit, &catalogue).unwrap();
    let endings: Vec<&str> = files.iter().map(|file| file.ending.as_str()).collect();
    assert_eq!(
        endings,
        [
            "-F_Cu.gbr",
            "-B_Cu.gbr",
            "-F_Mask.gbr",
            "-B_Mask.gbr",
            "-F_Silk.gbr",
            "-B_Silk.gbr",
            "-Edge_Cuts.gbr",
            "-PTH.drl",
            "-place.csv",
        ]
    );
    // The board has no hole without copper, so no file of them: a drill
    // file with no hole in it is one a maker's reader warns of. That
    // there is none is said with the files.
    assert_eq!(
        board
            .drilled(&circuit, &catalogue)
            .iter()
            .filter(|hole| !hole.plated)
            .count(),
        0
    );
    assert_eq!(
        board.fabrication_said(&circuit, &catalogue),
        ["no -NPTH.drl is written: the board has no holes without copper"]
    );
    // The same bytes every time, and nothing of the day or the computer.
    assert_eq!(board.fabrication(&circuit, &catalogue).unwrap(), files);

    let copper = board.copper(&circuit, &catalogue);
    for (ending, bit, function) in [
        ("-F_Cu.gbr", 1u8, "Copper,L1,Top"),
        ("-B_Cu.gbr", 2u8, "Copper,L2,Bot"),
    ] {
        let image = Image::read(file(&files, ending));
        assert_eq!(image.function, function);
        // Everything is dark: the board has no pour.
        assert!(image.drawn.iter().all(|(_, dark)| *dark));
        let [bare, covered] = held(&board, &image, |p| own(&copper, bit, 0.0, p));
        assert!(
            bare > 20_000 && covered > 1_500,
            "{ending}: {bare} {covered}"
        );
        // Piece for piece: each round pad and via a flash of its size
        // at its place, each stretch of track a stroke of its width.
        let on_layer: Vec<&Copper> = copper
            .iter()
            .filter(|piece| piece.layers & bit != 0)
            .collect();
        for piece in &on_layer {
            let found = image
                .drawn
                .iter()
                .any(|(drawn, _)| match (drawn, piece.core.as_slice()) {
                    (Drawn::Flash { at, across }, [one]) => {
                        let wanted = in_file(&board, *one);
                        (at[0] - wanted[0]).abs() < 1e-6
                            && (at[1] - wanted[1]).abs() < 1e-6
                            && (across - piece.r / 500.0).abs() < 1e-6
                    }
                    (Drawn::Stroke { a, b, across }, [from, to]) => {
                        let (from, to) = (in_file(&board, *from), in_file(&board, *to));
                        (a[0] - from[0]).abs() < 1e-6
                            && (a[1] - from[1]).abs() < 1e-6
                            && (b[0] - to[0]).abs() < 1e-6
                            && (b[1] - to[1]).abs() < 1e-6
                            && (across - piece.r / 500.0).abs() < 1e-6
                    }
                    (Drawn::Region { corners }, many) if many.len() > 2 => {
                        corners.len() == many.len()
                            && corners.iter().zip(many).all(|(corner, wanted)| {
                                let wanted = in_file(&board, *wanted);
                                (corner[0] - wanted[0]).abs() < 1e-6
                                    && (corner[1] - wanted[1]).abs() < 1e-6
                            })
                    }
                    _ => false,
                });
            assert!(found, "{ending}: {} is not in the file", piece.name);
        }
        assert_eq!(image.drawn.len(), on_layer.len(), "{ending}");
    }

    // The holes: each pad's and each via's, at its place, of its size.
    let mut wanted: Vec<(i64, i64, i64)> = Vec::new();
    for pad in board.pads(&circuit, &catalogue) {
        if pad.drill > 0 {
            let at = in_file(&board, [f64::from(pad.at[0]), f64::from(pad.at[1])]);
            wanted.push((
                (at[0] * 1000.0).round() as i64,
                (at[1] * 1000.0).round() as i64,
                i64::from(pad.drill),
            ));
        }
    }
    for via in &board.vias {
        let at = in_file(&board, [f64::from(via.at[0]), f64::from(via.at[1])]);
        wanted.push((
            (at[0] * 1000.0).round() as i64,
            (at[1] * 1000.0).round() as i64,
            i64::from(via.drill),
        ));
    }
    wanted.sort_unstable();
    assert!(
        wanted.len() == 92 && board.vias.len() == 7,
        "{}",
        wanted.len()
    );
    let mut read: Vec<(i64, i64, i64)> = drilled(file(&files, "-PTH.drl"))
        .into_iter()
        .map(|(at, size)| {
            (
                (at[0] * 1000.0).round() as i64,
                (at[1] * 1000.0).round() as i64,
                (size * 1000.0).round() as i64,
            )
        })
        .collect();
    read.sort_unstable();
    assert_eq!(read, wanted);
    // And every hole is inside a pad or a via of both sides' copper.
    for (ending, bit) in [("-F_Cu.gbr", 1u8), ("-B_Cu.gbr", 2u8)] {
        let image = Image::read(file(&files, ending));
        for (x, y, size) in &read {
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                let rim = *size as f64 / 2000.0 + 0.05;
                let p = [*x as f64 / 1000.0 + dx * rim, *y as f64 / 1000.0 + dy * rim];
                assert!(
                    image.copper_at(p),
                    "{ending}: no copper about the hole at {x}, {y}"
                );
            }
        }
        let _ = bit;
    }
    // The mask is open over each pad, a little wider, and over no via.
    let pads: Vec<Copper> = copper
        .iter()
        .filter(|piece| piece.kind == Kind::Pad)
        .cloned()
        .collect();
    for (ending, bit) in [("-F_Mask.gbr", 1u8), ("-B_Mask.gbr", 2u8)] {
        let image = Image::read(file(&files, ending));
        held(&board, &image, |p| own(&pads, bit, f64::from(MASK_BACK), p));
        for via in &board.vias {
            let at = in_file(&board, [f64::from(via.at[0]), f64::from(via.at[1])]);
            let under_a_pad = pads
                .iter()
                .any(|pad| pad.away([f64::from(via.at[0]), f64::from(via.at[1])]) < 60.0);
            assert!(under_a_pad || !image.copper_at(at));
        }
    }

    // The edge is the outline, closed.
    let edge = Image::read(file(&files, "-Edge_Cuts.gbr"));
    assert_eq!(edge.function, "Profile,NP");
    assert_eq!(edge.drawn.len(), board.outline.len());
    let [left, top, right, bottom] = board.extent().unwrap();
    let (wide, tall) = (
        f64::from(right - left) / 1000.0,
        f64::from(bottom - top) / 1000.0,
    );
    let mut ends = Vec::new();
    for (drawn, _) in &edge.drawn {
        let Drawn::Stroke { a, b, .. } = drawn else {
            panic!("{drawn:?}");
        };
        ends.push((*a, *b));
        for p in [a, b] {
            assert!((0.0..=wide).contains(&p[0]) && (0.0..=tall).contains(&p[1]));
        }
    }
    for index in 0..ends.len() {
        assert_eq!(ends[index].1, ends[(index + 1) % ends.len()].0);
    }

    // What is printed: every part's outline and name, inside the board
    // or just about it, on the side it is on.
    let front = Image::read(file(&files, "-F_Silk.gbr"));
    assert!(front.drawn.len() > 300, "{}", front.drawn.len());
    for (drawn, _) in &front.drawn {
        let Drawn::Stroke { a, b, across } = drawn else {
            panic!("{drawn:?}");
        };
        assert_eq!(*across, 0.15);
        for p in [a, b] {
            assert!(
                (-3.0..=wide + 3.0).contains(&p[0]) && (-3.0..=tall + 3.0).contains(&p[1]),
                "{p:?}"
            );
        }
    }
    // Each side has the name of everything that has pads on it: what
    // stands on it, and what is soldered on it from the other side.
    let back = Image::read(file(&files, "-B_Silk.gbr"));
    assert!(back.drawn.len() > 100, "{}", back.drawn.len());

    // Where each part goes.
    let places = file(&files, "-place.csv");
    let rows: Vec<&str> = places.split("\r\n").collect();
    assert_eq!(
        rows[0],
        "Designator,Value,Footprint,Mid X,Mid Y,Rotation,Layer"
    );
    let parts = board
        .parts
        .iter()
        .filter(|placed| placed.reference.is_some() && placed.at.is_some())
        .count();
    assert_eq!(rows.len(), parts + 2);
    let r1 = board
        .parts
        .iter()
        .find(|placed| placed.reference.as_deref() == Some("R1"))
        .unwrap();
    let at = in_file(
        &board,
        r1.at
            .map(|at| [f64::from(at[0]), f64::from(at[1])])
            .unwrap(),
    );
    let row = rows.iter().find(|row| row.starts_with("R1,")).unwrap();
    let cells: Vec<&str> = row.split(',').collect();
    assert_eq!(cells[2], r1.footprint);
    assert_eq!(
        cells[3].parse::<f64>().unwrap(),
        (at[0] * 1000.0).round() / 1000.0
    );
    assert_eq!(
        cells[4].parse::<f64>().unwrap(),
        (at[1] * 1000.0).round() / 1000.0
    );
    assert_eq!(cells[5], r1.rot.to_string());
    assert_eq!(cells[6], "top");

    // Kept, so that a change to what is written is read before it is
    // committed.
    let kept = fixtures().join("boards/made/overdrive-125B-routed");
    for made in &files {
        let path = kept.join(format!("overdrive{}", made.ending));
        if std::env::var_os("DAUDIO_UPDATE_BOARDS").is_some() {
            fs::create_dir_all(&kept).unwrap();
            fs::write(&path, &made.text).unwrap();
        }
        assert_eq!(
            made.text,
            fs::read_to_string(&path).unwrap_or_default(),
            "{} is not the one kept; store it again with DAUDIO_UPDATE_BOARDS=1 and read the \
             difference",
            path.display()
        );
    }
}

/// What the files of an export say of each other, for every reference
/// circuit: its board for a box that holds it, placed and routed by the
/// product, and the overdrive's as it is kept.
#[test]
fn the_files_of_every_reference_boards_export_agree_with_each_other() {
    let catalogue = parts::seed();
    let (board, kept, _) = overdrive();
    let found = read::files_agree("the kept overdrive", &board, &kept, &catalogue);
    assert_eq!([found.pads, found.vias, found.bare], [85, 7, 0]);
    let mut pads = 0;
    // The two large ones are placed and not routed: their files are
    // their pads and holes, which is what is held here.
    for (name, outline, routed) in [
        ("booster.json", [60_000, 50_000], true),
        ("overdrive.json", [80_000, 80_000], true),
        ("power-amp.json", [200_000, 160_000], false),
        ("tube-amp.json", [200_000, 160_000], false),
    ] {
        let of = circuit(name);
        let mut ops = vec![
            json!({"op": "outline", "points": [[0, 0], [outline[0], 0], outline, [0, outline[1]]]}),
            json!({"op": "place_all"}),
        ];
        if routed {
            ops.push(json!({"op": "route_all"}));
        }
        let ops: Vec<BoardOp> = serde_json::from_value(json!(ops)).unwrap();
        let (board, _) = Board::started(&of, &catalogue)
            .and_then(|(board, _)| board.changed_by(&ops, &of, &catalogue))
            .unwrap_or_else(|said| panic!("{name}: {said:?}"));
        let found = read::files_agree(name, &board, &of, &catalogue);
        assert!(found.pads > 0, "{name}");
        pads += found.pads;
    }
    assert!(pads > 300, "{pads}");
    // One with holes that have no copper: a potentiometer behind the
    // board, whose bush and tab come through it.
    let of = circuit("overdrive.json");
    let ops: Vec<BoardOp> = serde_json::from_value(json!([
        {"op": "footprint", "ref": "RV1", "footprint": "POT-16-30"},
        {"op": "enclosure", "name": "125B"},
        {"op": "place_all"},
        {"op": "route_all"},
    ]))
    .unwrap();
    let (board, _) = Board::started(&of, &catalogue)
        .and_then(|(board, _)| board.changed_by(&ops, &of, &catalogue))
        .unwrap();
    let found = read::files_agree("a bush through the board", &board, &of, &catalogue);
    assert_eq!(found.bare, 2);
}

#[test]
fn a_pour_is_written_cut_back_from_other_nets_and_the_edge() {
    let (board, circuit, catalogue) = overdrive();
    let ops: Vec<BoardOp> =
        serde_json::from_value(json!([{ "op": "zone", "net": "gnd", "layer": "back" }])).unwrap();
    let (poured, _) = board.changed_by(&ops, &circuit, &catalogue).unwrap();
    let files = poured.fabrication(&circuit, &catalogue).unwrap();
    let image = Image::read(file(&files, "-B_Cu.gbr"));
    assert!(image.drawn.iter().any(|(_, dark)| !*dark));
    let copper = poured.copper(&circuit, &catalogue);
    let rules = poured.rules.set();
    let (clearance, edge) = (f64::from(rules.clearance), f64::from(rules.edge));
    let [left, top, right, bottom] = poured.extent().unwrap();
    let [bare, covered] = held(&poured, &image, |p| {
        let mut nearest_own = f64::INFINITY;
        let mut nearest_other = f64::INFINITY;
        for piece in copper.iter().filter(|piece| piece.layers & 2 != 0) {
            if piece.net.as_deref() == Some("gnd") {
                nearest_own = nearest_own.min(piece.away(p));
            } else {
                nearest_other = nearest_other.min(piece.away(p));
            }
        }
        // The outline is a rectangle here: how far inside it.
        let inside = (p[0] - f64::from(left))
            .min(f64::from(right) - p[0])
            .min(p[1] - f64::from(top))
            .min(f64::from(bottom) - p[1]);
        let near = |value: f64| value.abs() <= 3.0;
        if near(nearest_own)
            || near(nearest_other)
            || near(nearest_other - clearance)
            || near(inside - edge)
        {
            return None;
        }
        Some(
            nearest_own < 0.0
                || nearest_other < 0.0
                || (nearest_other > clearance && inside > edge),
        )
    });
    // Most of the back is copper now, and the other nets stand clear.
    assert!(covered > bare, "{bare} {covered}");
    // The front is as it was.
    assert_eq!(
        file(&files, "-F_Cu.gbr"),
        file(
            &board.fabrication(&circuit, &catalogue).unwrap(),
            "-F_Cu.gbr"
        )
    );
}

#[test]
fn the_kicad_file_holds_the_same_board() {
    let (board, circuit, catalogue) = overdrive();
    let text = board.kicad(&circuit, &catalogue).unwrap();
    assert_eq!(board.kicad(&circuit, &catalogue).unwrap(), text);
    let file = sexp(&text);
    assert_eq!(file.named(), "kicad_pcb");
    assert_eq!(file.one("version").list()[1].word(), "20211014");
    assert_eq!(file.one("generator").list()[1].word(), "daudio");
    let layers: Vec<&str> = file.one("layers").list()[1..]
        .iter()
        .map(|layer| layer.list()[1].word())
        .collect();
    for wanted in [
        "F.Cu",
        "B.Cu",
        "F.SilkS",
        "F.Mask",
        "B.Mask",
        "Edge.Cuts",
        "F.CrtYd",
    ] {
        assert!(layers.contains(&wanted), "{wanted}");
    }

    // Nets: one for nothing, then each net with copper or a pad.
    let nets: BTreeMap<i64, &str> = file
        .all("net")
        .map(|net| (net.list()[1].word().parse().unwrap(), net.list()[2].word()))
        .collect();
    assert_eq!(nets[&0], "");
    let pads = board.pads(&circuit, &catalogue);
    let mut wanted_nets: Vec<&str> = pads.iter().filter_map(|pad| pad.net.as_deref()).collect();
    wanted_nets.sort_unstable();
    wanted_nets.dedup();
    assert_eq!(
        nets.values().skip(1).copied().collect::<Vec<_>>(),
        wanted_nets
    );

    // Every pad where the board has it, of its size, on its net.
    let mut read = Vec::new();
    for footprint in file.all("footprint") {
        let at = footprint.one("at");
        assert_eq!(at.list().len(), 3, "a footprint is written unturned");
        for pad in footprint.all("pad") {
            // A hole for a screw, plated or not, is no pad of the
            // circuit's.
            if pad.list()[2].word() == "np_thru_hole" || footprint.list()[1].word() == "daudio:HOLE"
            {
                continue;
            }
            let on = pad.one("at");
            let net = pad
                .all("net")
                .next()
                .map(|net| net.list()[2].word().to_owned());
            if let Some(net) = &net {
                let number: i64 = pad.one("net").list()[1].word().parse().unwrap();
                assert_eq!(nets[&number], net);
            }
            let drill = pad.all("drill").next().map_or(0, |drill| drill.um(1));
            read.push((at.um(1) + on.um(1), at.um(2) + on.um(2), drill, net));
        }
    }
    let mut wanted: Vec<_> = pads
        .iter()
        .map(|pad| {
            (
                i64::from(pad.at[0]),
                i64::from(pad.at[1]),
                i64::from(pad.drill),
                pad.net.clone(),
            )
        })
        .collect();
    read.sort();
    wanted.sort();
    assert_eq!(read, wanted);
    assert_eq!(
        file.all("footprint").count(),
        board
            .parts
            .iter()
            .filter(|placed| placed.at.is_some())
            .count()
            + board.holes.len()
    );

    // Tracks, vias and the edge.
    let stretches: usize = board
        .tracks
        .iter()
        .map(|track| track.points.len() - 1)
        .sum();
    assert_eq!(file.all("segment").count(), stretches);
    let first = file.one("segment");
    let track = &board.tracks[0];
    assert_eq!(
        [first.one("start").um(1), first.one("start").um(2)],
        [i64::from(track.points[0][0]), i64::from(track.points[0][1])]
    );
    assert_eq!(first.one("width").um(1), i64::from(track.width));
    assert_eq!(
        nets[&first.one("net").list()[1].word().parse().unwrap()],
        track.net
    );
    assert_eq!(file.all("via").count(), board.vias.len());
    let edge: Vec<_> = file
        .all("gr_line")
        .filter(|line| line.one("layer").list()[1].word() == "Edge.Cuts")
        .collect();
    assert_eq!(edge.len(), board.outline.len());
    assert_eq!(
        [edge[1].one("start").um(1), edge[1].one("start").um(2)],
        [
            i64::from(board.outline[1][0]),
            i64::from(board.outline[1][1])
        ]
    );
    // Everything has a mark of its own.
    let mut marks: Vec<&str> = Vec::new();
    fn marks_of<'a>(item: &'a Sexp, marks: &mut Vec<&'a str>) {
        if let Sexp::List(items) = item {
            if items.first() == Some(&Sexp::Word("tstamp".to_owned())) {
                marks.push(items[1].word());
            }
            for inner in items {
                marks_of(inner, marks);
            }
        }
    }
    marks_of(&file, &mut marks);
    let count = marks.len();
    marks.sort_unstable();
    marks.dedup();
    assert_eq!(marks.len(), count);

    let kept = fixtures().join("boards/made/overdrive-125B-routed/overdrive.kicad_pcb");
    if std::env::var_os("DAUDIO_UPDATE_BOARDS").is_some() {
        fs::create_dir_all(kept.parent().unwrap()).unwrap();
        fs::write(&kept, &text).unwrap();
    }
    assert_eq!(text, fs::read_to_string(&kept).unwrap_or_default());

    // A pour goes with it, as its outline: KiCad fills it.
    let ops: Vec<BoardOp> =
        serde_json::from_value(json!([{ "op": "zone", "net": "gnd", "layer": "back" }])).unwrap();
    let (poured, _) = board.changed_by(&ops, &circuit, &catalogue).unwrap();
    let file = sexp(&poured.kicad(&circuit, &catalogue).unwrap());
    let zone = file.one("zone");
    assert_eq!(zone.one("net_name").list()[1].word(), "gnd");
    assert_eq!(zone.one("layer").list()[1].word(), "B.Cu");
    assert_eq!(
        zone.one("polygon").one("pts").all("xy").count(),
        poured.zones[0].outline.len()
    );
}

#[test]
fn what_cannot_be_made_is_said() {
    let catalogue = parts::seed();
    let booster = circuit("booster.json");
    let (board, _) = Board::started(&booster, &catalogue).unwrap();
    // No outline yet.
    let said = board.fabrication(&booster, &catalogue).unwrap_err();
    assert!(said.contains("the board has no outline yet"), "{said}");
    assert!(
        board
            .kicad(&booster, &catalogue)
            .unwrap_err()
            .contains("no outline")
    );
    // A stripboard is built from its list.
    let ops: Vec<BoardOp> = serde_json::from_value(json!([{ "op": "strip_all" }])).unwrap();
    let (strips, _) = board.changed_by(&ops, &booster, &catalogue).unwrap();
    let said = strips.fabrication(&booster, &catalogue).unwrap_err();
    assert!(
        said.contains("a stripboard is built by hand from its list"),
        "{said}"
    );
}

/// A box with what place all gives a circuit in it, and the board's
/// own places for what the board holds.
fn boxed(circuit: &Circuit, board: &Board, catalogue: &[Part], name: &str) -> Enclosure {
    let ops: Vec<EnclosureOp> = serde_json::from_value(json!([
        {"op": "box", "name": name},
        {"op": "place_all"},
    ]))
    .unwrap();
    ops.iter().fold(Enclosure::new(), |now, op| {
        now.changed_by(circuit, Some(board), catalogue, op)
            .unwrap()
            .0
    })
}

/// Where a thing of an enclosure is on the board's sheet, worked out
/// here: the enclosure sees its back and its sides with the top's edge
/// up, the sheet draws the end with the face's edge down and the sides
/// with the jacks' end up.
fn on_sheet(panel: &str, at: [i32; 2], outer: [i32; 3]) -> (&'static str, [i32; 2]) {
    let [wide, long, deep] = outer;
    match panel {
        "top" => ("face", at),
        "back" => ("end", [wide - at[0], deep - at[1]]),
        "right" => ("right side", [at[1], long - at[0]]),
        "left" => ("left side", [at[1], at[0]]),
        other => panic!("{other}"),
    }
}

#[test]
fn the_drilling_template_is_the_box_at_full_size_with_a_hole_for_each_control() {
    use daudio_core::board::enclosure_named;
    let (board, circuit, catalogue) = overdrive();
    let template = board.drilling(&circuit, &catalogue, None).unwrap();
    let known = enclosure_named("125B").unwrap();
    // A hole for each control and the lamp, where its shaft is: the
    // board is seen from its back, so mirrored across.
    let mut controls = 0;
    for placed in &board.parts {
        let Some(panel) = board
            .footprint(&placed.footprint)
            .and_then(|footprint| footprint.panel)
        else {
            continue;
        };
        controls += 1;
        let on = placed.point([panel[0], panel[1]]).unwrap();
        let name = placed.reference.clone().unwrap();
        let hole = template
            .holes
            .iter()
            .find(|hole| hole.what == name)
            .unwrap_or_else(|| panic!("no hole for {name}"));
        assert_eq!(hole.panel, "face");
        assert_eq!(hole.drill, panel[2]);
        assert_eq!(
            hole.at,
            [
                known.board_at[0] + known.board[0] - on[0],
                known.board_at[1] + on[1]
            ],
            "{name}"
        );
        // Inside the face, with room for its nut.
        assert!(
            hole.at[0] > 6_000 && hole.at[0] < known.outer[0] - 6_000,
            "{name}"
        );
    }
    assert!(controls >= 3, "{controls}");
    // Everything else is the enclosure's: what its place all puts on the
    // box for this circuit, by the circuit's own names, each with the
    // hole its kind takes.
    let enclosure = boxed(&circuit, &board, &catalogue, "125B");
    let rest: Vec<(&str, &str, [i32; 2], i32)> = template.holes[controls..]
        .iter()
        .map(|hole| (hole.panel, hole.what.as_str(), hole.at, hole.drill))
        .collect();
    let wanted: Vec<(&str, &str, [i32; 2], i32)> = enclosure
        .items
        .iter()
        .filter(|item| {
            !template.holes[..controls]
                .iter()
                .any(|hole| hole.what == item.what)
        })
        .map(|item| {
            let (panel, at) = on_sheet(&item.panel, item.at, known.outer);
            (panel, item.what.as_str(), at, item.drill())
        })
        .collect();
    assert_eq!(rest, wanted);
    let names: Vec<(&str, &str)> = rest.iter().map(|hole| (hole.0, hole.1)).collect();
    assert_eq!(
        names,
        [
            ("face", "footswitch"),
            ("face", "lamp"),
            ("end", "9V"),
            ("end", "in"),
            ("end", "out"),
        ]
    );
    // The input is on the right of the end as it is drawn, the face's
    // edge down, and the supply between the jacks.
    let across = |what: &str| rest.iter().find(|hole| hole.1 == what).unwrap().2[0];
    assert!(across("in") > across("9V") && across("9V") > across("out"));
    assert!(template.elsewhere.is_empty());
    // The footswitch is clear of the board, and no two holes of a panel
    // run into each other.
    let footswitch = &template.holes[controls];
    assert!(footswitch.at[1] - 9_000 > known.board_at[1] + known.board[1]);
    for (index, one) in template.holes.iter().enumerate() {
        for other in &template.holes[index + 1..] {
            if one.panel == other.panel {
                let apart =
                    f64::from(one.at[0] - other.at[0]).hypot(f64::from(one.at[1] - other.at[1]));
                assert!(
                    apart > f64::from(one.drill + other.drill) / 2.0 + 2_000.0,
                    "{} and {}",
                    one.what,
                    other.what
                );
            }
        }
    }
    // A sheet of A4 in millimetres, so that a millimetre is one; the
    // ruler is 100 of them; each hole is a circle of its size.
    assert!(template.svg.starts_with(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"210mm\" height=\"297mm\" viewBox=\"0 0 \
         210 297\">"
    ));
    assert!(template.svg.contains("<path d=\"M15 24H115"));
    assert!(template.svg.contains("it is 100 mm long"));
    assert_eq!(
        template.svg.matches("<circle").count(),
        template.holes.len()
    );
    assert!(template.svg.contains(&format!(
        // Under the end panel, which is as high as the box is deep, and
        // a gap of 16 mm.
        "<rect x=\"15\" y=\"{}\" width=\"{}\" height=\"{}\"",
        f64::from(42_000 + known.outer[2] + 16_000) / 1000.0,
        f64::from(known.outer[0]) / 1000.0,
        f64::from(known.outer[1]) / 1000.0
    )));
    let kept = fixtures().join("boards/made/overdrive-125B-routed/overdrive-drilling.svg");
    if std::env::var_os("DAUDIO_UPDATE_BOARDS").is_some() {
        fs::write(&kept, &template.svg).unwrap();
    }
    assert_eq!(template.svg, fs::read_to_string(&kept).unwrap_or_default());

    // Where the project has an enclosure that is this box, the sheet is
    // of its things where it has them: a jack that was moved is drilled
    // where it was moved to, and what was taken off is not drilled.
    let ops: Vec<EnclosureOp> = serde_json::from_value(json!([
        {"op": "place", "what": "out", "panel": "back", "at": [20000, 14000]},
        {"op": "remove", "what": "footswitch"},
    ]))
    .unwrap();
    let moved = ops.iter().fold(enclosure.clone(), |now, op| {
        now.changed_by(&circuit, Some(&board), &catalogue, op)
            .unwrap()
            .0
    });
    let of_project = board.drilling(&circuit, &catalogue, Some(&moved)).unwrap();
    let out = of_project
        .holes
        .iter()
        .find(|hole| hole.what == "out")
        .unwrap();
    assert_eq!(
        (out.panel, out.at),
        on_sheet("back", [20_000, 14_000], known.outer)
    );
    assert!(
        !of_project
            .holes
            .iter()
            .any(|hole| hole.what == "footswitch")
    );
    // An enclosure that is another box is not this board's.
    let other = boxed(&circuit, &board, &catalogue, "1590BB");
    assert_eq!(
        board
            .drilling(&circuit, &catalogue, Some(&other))
            .unwrap()
            .svg,
        template.svg
    );

    // Every box's holes fit its panels; the narrow one has its jacks in
    // its sides.
    for known in daudio_core::board::enclosures() {
        let ops: Vec<BoardOp> =
            serde_json::from_value(json!([{ "op": "enclosure", "name": known.name }])).unwrap();
        let booster = circuit_named("booster.json");
        let (started, _) = Board::started(&booster, &catalogue).unwrap();
        let (boxed, _) = started.changed_by(&ops, &booster, &catalogue).unwrap();
        let (holes, _) = boxed.panel_holes(&booster, &catalogue, None).unwrap();
        for hole in &holes {
            let size = match hole.panel {
                "face" => [known.outer[0], known.outer[1]],
                "end" => [known.outer[0], known.outer[2]],
                _ => [known.outer[2], known.outer[1]],
            };
            let rim = hole.drill / 2 + 3_000;
            assert!(
                hole.at[0] >= rim
                    && hole.at[0] <= size[0] - rim
                    && hole.at[1] >= rim
                    && hole.at[1] <= size[1] - rim,
                "{}: {} on the {}",
                known.name,
                hole.what,
                hole.panel
            );
        }
        let sides = holes
            .iter()
            .filter(|hole| hole.panel.ends_with("side"))
            .count();
        // The two narrow ones have no room at the end for two jacks
        // clear of the corner bosses with the supply between them.
        // So has the 1590DD, whose drawing does not say how far its
        // corner bosses stand in: its jacks are kept away from them.
        let sideways = matches!(known.name, "1590A" | "1590B" | "1590DD");
        assert_eq!(sides, if sideways { 2 } else { 0 }, "{}", known.name);
        assert!(
            boxed
                .drilling(&booster, &catalogue, None)
                .unwrap()
                .svg
                .len()
                > 1_000
        );
    }
    // No box, no template.
    let booster = circuit_named("booster.json");
    let (bare, _) = Board::started(&booster, &catalogue).unwrap();
    assert!(
        bare.drilling(&booster, &catalogue, None)
            .unwrap_err()
            .contains("the board is for no enclosure")
    );
}

#[test]
fn the_drilling_template_follows_the_circuit_and_not_a_pedal() {
    // The board made for the print is of a circuit with one input, one
    // output and a supply called `plus`: a bypass goes between its
    // input and its output, so it has a footswitch, and its holes are
    // by its own names.
    let (board, circuit, catalogue) = made();
    let ops: Vec<BoardOp> =
        serde_json::from_value(json!([{ "op": "enclosure", "name": "1590BB" }])).unwrap();
    let (in_a_box, _) = board.changed_by(&ops, &circuit, &catalogue).unwrap();
    let (holes, _) = in_a_box.panel_holes(&circuit, &catalogue, None).unwrap();
    let mut names: Vec<&str> = holes.iter().map(|hole| hole.what.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        ["RV1", "RV2", "footswitch", "from", "lamp", "plus", "to"]
    );

    // A circuit that is no pedal: no input, two outputs, and two
    // supplies either side of the ground. The sheet has a jack for each
    // output and a socket for each supply, and no footswitch, no `in`,
    // no `out` and no `supply`, which it had whatever the circuit was.
    let circuit = Circuit::from_json(
        &json!({
            "format": 1,
            "name": "No input",
            "components": [
                {"ref": "R1", "kind": "resistor", "value": "10k", "at": [0, 0],
                 "pins": {"1": "under", "2": "a"}},
                {"ref": "R2", "kind": "resistor", "value": "4.7k", "at": [0, 10],
                 "pins": {"1": "a", "2": "b"}},
                {"ref": "R3", "kind": "resistor", "value": "22k", "at": [0, 20],
                 "pins": {"1": "b", "2": "com"}},
                {"ref": "R4", "kind": "resistor", "value": "100k", "at": [0, 30],
                 "pins": {"1": "over", "2": "b"}},
            ],
            "nets": [
                {"name": "com", "class": "ground"},
                {"name": "a", "class": "signal"},
                {"name": "b", "class": "signal"},
                {"name": "under", "class": "supply"},
                {"name": "over", "class": "supply"},
            ],
            "ports": [
                {"name": "left", "kind": "output", "net": "a", "at": [-10, 0]},
                {"name": "right", "kind": "output", "net": "b", "at": [-10, 10]},
                {"name": "minus12", "kind": "supply", "net": "under", "voltage": "-12",
                 "at": [-10, 20]},
                {"name": "phantom", "kind": "supply", "net": "over", "voltage": "48",
                 "at": [-10, 30]},
            ],
        })
        .to_string(),
    )
    .unwrap();
    let ops: Vec<BoardOp> = serde_json::from_value(json!([
        {"op": "enclosure", "name": "1590DD"},
        {"op": "place_all"},
    ]))
    .unwrap();
    let (board, _) = Board::started(&circuit, &catalogue)
        .and_then(|(board, _)| board.changed_by(&ops, &circuit, &catalogue))
        .unwrap();
    let template = board.drilling(&circuit, &catalogue, None).unwrap();
    let said: Vec<(&str, &str)> = template
        .holes
        .iter()
        .map(|hole| (hole.panel, hole.what.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("end", "minus12"),
            ("end", "phantom"),
            ("left side", "left"),
            ("left side", "right"),
        ]
    );
    // They are the enclosure's own, and its check finds nothing in
    // another's way.
    let enclosure = boxed(&circuit, &board, &catalogue, "1590DD");
    let check = enclosure.check(&circuit, Some(&board), &catalogue);
    assert_eq!(check.faults, Vec::<String>::new());
    for hole in &template.holes {
        assert!(
            template.svg.contains(&format!(">{} ", hole.what)),
            "{}",
            hole.what
        );
    }
}

/// What gerbv says of a set of files that is no note: its warnings and
/// its errors. None where there is no gerbv, which is said. gerbv notes
/// each X2 attribute and each comment it passes over, and those are
/// expected.
fn gerbv(files: &[FabFile], name: &str) -> Option<Vec<String>> {
    let required = std::env::var("DAUDIO_GERBV_TESTS").is_ok_and(|said| said == "required");
    let found = std::process::Command::new("gerbv")
        .arg("--version")
        .output();
    if found.is_err() {
        assert!(!required, "there is no gerbv on this computer");
        eprintln!("skipped: there is no gerbv on this computer");
        return None;
    }
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("gerbv-{name}"));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    let mut said = Vec::new();
    // Each file by itself, so that a warning is of that file, and then
    // the print over the copper and the edge as one picture.
    let mut sets: Vec<Vec<&str>> = files
        .iter()
        .filter(|file| file.ending.ends_with(".gbr") || file.ending.ends_with(".drl"))
        .map(|file| vec![file.ending.as_str()])
        .collect();
    sets.push(vec![
        "-F_Silk.gbr",
        "-PTH.drl",
        "-F_Cu.gbr",
        "-Edge_Cuts.gbr",
    ]);
    sets.push(vec![
        "-B_Silk.gbr",
        "-PTH.drl",
        "-B_Cu.gbr",
        "-Edge_Cuts.gbr",
    ]);
    for file in files {
        fs::write(directory.join(format!("{name}{}", file.ending)), &file.text).unwrap();
    }
    for (index, set) in sets.iter().enumerate() {
        let picture = directory.join(format!("{index}{}.png", set[0].replace('.', "-")));
        let ran = std::process::Command::new("gerbv")
            .args(["-x", "png", "-D", "300", "-o"])
            .arg(&picture)
            .args(
                set.iter()
                    .map(|ending| directory.join(format!("{name}{ending}"))),
            )
            .output()
            .unwrap();
        let all = [ran.stdout, ran.stderr].concat();
        for line in String::from_utf8_lossy(&all).lines() {
            let lower = line.to_lowercase();
            if lower.contains("warning") || lower.contains("error") || lower.contains("critical") {
                said.push(format!("{}: {line}", set.join(" ")));
            }
        }
        assert!(
            ran.status.success(),
            "{set:?}: gerbv ended with {}",
            ran.status
        );
        assert!(
            fs::metadata(&picture).is_ok_and(|file| file.len() > 0),
            "{set:?}: gerbv drew no picture"
        );
    }
    Some(said)
}

#[test]
fn gerbv_reads_what_is_written_without_a_warning() {
    let (board, circuit, catalogue) = overdrive();
    let files = board.fabrication(&circuit, &catalogue).unwrap();
    if let Some(said) = gerbv(&files, "overdrive") {
        assert_eq!(said, Vec::<String>::new());
    }
}

/// A board made for the purpose, of a circuit that is none of ours: a
/// few parts of several kinds on a board of its own size, placed and
/// routed by the product, with a hole for a screw and words of its own.
fn made() -> (Board, Circuit, Vec<Part>) {
    let circuit = Circuit::from_json(
        &json!({
            "format": 1,
            "name": "Made for the print",
            "components": [
                {"ref": "R1", "kind": "resistor", "value": "10k", "at": [0, 0],
                 "pins": {"1": "sig", "2": "a"}},
                {"ref": "R2", "kind": "resistor", "value": "4.7k", "at": [0, 10],
                 "pins": {"1": "plus", "2": "a"}},
                {"ref": "C1", "kind": "capacitor_polarized", "value": "220u", "at": [0, 20],
                 "pins": {"+": "a", "-": "com"}},
                {"ref": "C2", "kind": "capacitor", "value": "100n", "at": [0, 30],
                 "pins": {"1": "a", "2": "b"}},
                {"ref": "L1", "kind": "inductor", "value": "10m", "at": [10, 0],
                 "pins": {"1": "b", "2": "far"}},
                {"ref": "RV1", "kind": "potentiometer", "value": "100k lin", "at": [10, 10],
                 "pins": {"1": "com", "2": "far", "3": "b"}},
                {"ref": "RV2", "kind": "potentiometer", "value": "10k log", "at": [10, 20],
                 "pins": {"1": "com", "2": "b", "3": "a"}},
            ],
            "nets": [
                {"name": "com", "class": "ground"},
                {"name": "plus", "class": "supply"},
                {"name": "sig", "class": "signal"},
                {"name": "a", "class": "signal"},
                {"name": "b", "class": "signal"},
                {"name": "far", "class": "signal"},
            ],
            "ports": [
                {"name": "from", "kind": "input", "net": "sig", "at": [-10, 0]},
                {"name": "to", "kind": "output", "net": "far", "at": [-10, 10]},
                {"name": "plus", "kind": "supply", "net": "plus", "voltage": "24", "at": [-10, 20]},
            ],
        })
        .to_string(),
    )
    .unwrap();
    let catalogue = parts::seed();
    let ops: Vec<BoardOp> = serde_json::from_value(json!([
        {"op": "outline", "points": [[0, 0], [70000, 0], [70000, 50000], [0, 50000]]},
        {"op": "hole", "at": [3500, 46500], "drill": 3200, "clear": 1500},
        {"op": "hole", "at": [66500, 3500], "drill": 3200, "plated": true},
        {"op": "keepout", "name": "bracket", "area": [30000, 40000, 40000, 50000]},
        {"op": "text", "at": [60000, 47000], "text": "REV A", "size": 1500},
        {"op": "place_all"},
        {"op": "route_all"},
    ]))
    .unwrap();
    let (board, _) = Board::started(&circuit, &catalogue)
        .and_then(|(board, _)| board.changed_by(&ops, &circuit, &catalogue))
        .unwrap();
    assert_eq!(board.problems(), Vec::new(), "the made board");
    (board, circuit, catalogue)
}

/// Holds what is printed on each side of a board to what a maker
/// expects of it: everything that has pads on a side is named there or
/// said to have found no room, and a name is over no pad, no hole, no
/// outline and no other name. The names are looked for in the file as
/// it reads back: a stroke that comes into a name's room and is not
/// wholly inside it is something else printed over the name.
fn print_is_clear(board: &Board, circuit: &Circuit, catalogue: &[Part]) -> Vec<String> {
    let files = board.fabrication(circuit, catalogue).unwrap();
    let copper = board.copper(circuit, catalogue);
    let holes = board.drilled(circuit, catalogue);
    let layers = board.layer_names().len();
    let mut unplaced = Vec::new();
    for (side, ending, bit) in [
        ("front", "-F_Silk.gbr", 1u8),
        ("back", "-B_Silk.gbr", 1u8 << (layers - 1)),
    ] {
        let image = Image::read(file(&files, ending));
        let print = board.print(side);
        for (of, placed) in board.parts.iter().enumerate() {
            let Some(footprint) = board.footprint(&placed.footprint) else {
                continue;
            };
            let on_it = placed.side == side || footprint.pads.iter().any(|pad| pad.drill > 0);
            let name = placed
                .reference
                .as_ref()
                .or(placed.port.as_ref())
                .or(placed.pad.as_ref())
                .unwrap();
            let named = print.names.iter().filter(|known| known.of == of).count();
            let left_out = print.unplaced.iter().filter(|known| *known == name).count();
            assert_eq!(
                named + left_out,
                usize::from(on_it && placed.at.is_some()),
                "{name} on the {side}"
            );
        }
        for printed in &print.names {
            let letters = printed.name.chars().count() as f64;
            let middle = in_file(board, [f64::from(printed.at[0]), f64::from(printed.at[1])]);
            // A letter is a millimetre tall in a cell a millimetre wide.
            let room = |more: f64| {
                [
                    middle[0] - letters / 2.0 - more,
                    middle[1] - 0.5 - more,
                    middle[0] + letters / 2.0 + more,
                    middle[1] + 0.5 + more,
                ]
            };
            let within = |p: [f64; 2], room: [f64; 4]| {
                p[0] >= room[0] && p[0] <= room[2] && p[1] >= room[1] && p[1] <= room[3]
            };
            let mut own = 0;
            for (drawn, _) in &image.drawn {
                let Drawn::Stroke { a, b, .. } = drawn else {
                    panic!("{drawn:?}");
                };
                let comes_in = (0..=200).any(|step| {
                    let t = f64::from(step) / 200.0;
                    within(
                        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
                        room(0.1),
                    )
                });
                if comes_in {
                    assert!(
                        within(*a, room(0.001)) && within(*b, room(0.001)),
                        "{side}: something is printed over the name {}: a stroke from {a:?} \
                         to {b:?}",
                        printed.name
                    );
                    own += 1;
                }
            }
            assert!(own > 0, "{side}: the name {} is not drawn", printed.name);
            // No pad of this side and no hole under it.
            let mut y = -0.5;
            while y <= 0.5 {
                let mut x = -letters / 2.0;
                while x <= letters / 2.0 {
                    let p = [
                        f64::from(printed.at[0]) + x * 1000.0,
                        f64::from(printed.at[1]) + y * 1000.0,
                    ];
                    for piece in &copper {
                        if piece.kind == Kind::Pad && piece.layers & bit != 0 {
                            assert!(
                                piece.away(p) > 75.0,
                                "{side}: the name {} is over {}",
                                printed.name,
                                piece.name
                            );
                        }
                    }
                    for hole in &holes {
                        let away =
                            (p[0] - f64::from(hole.at[0])).hypot(p[1] - f64::from(hole.at[1]));
                        assert!(
                            away > f64::from(hole.drill) / 2.0 + 75.0,
                            "{side}: the name {} is over a hole",
                            printed.name
                        );
                    }
                    x += 0.1;
                }
                y += 0.1;
            }
        }
        unplaced.extend(print.unplaced.iter().map(|name| format!("{side}: {name}")));
    }
    unplaced
}

#[test]
fn a_name_is_printed_over_nothing_else_on_any_board() {
    // The overdrive's board had C6 over U1's outline, Q2 over C10's, C1
    // over R16's and C2 over C1's circle, and nothing by the nine pads
    // of its potentiometers on the side they are soldered on.
    let (board, circuit, catalogue) = overdrive();
    assert_eq!(
        print_is_clear(&board, &circuit, &catalogue),
        Vec::<String>::new()
    );
    let front = board.print("front");
    for name in ["RV1", "RV2", "RV3"] {
        let of = board
            .parts
            .iter()
            .position(|placed| placed.reference.as_deref() == Some(name))
            .unwrap();
        assert_eq!(board.parts[of].side, "back");
        assert!(front.names.iter().any(|printed| printed.of == of), "{name}");
    }
    // A board that is none of ours, with a hole and words of its own.
    let (board, circuit, catalogue) = made();
    assert_eq!(
        print_is_clear(&board, &circuit, &catalogue),
        Vec::<String>::new()
    );
    // It has a hole with no copper, and so a file of them; its plated
    // hole is drilled with the pads' and the vias'.
    let files = board.fabrication(&circuit, &catalogue).unwrap();
    assert_eq!(drilled(file(&files, "-NPTH.drl")).len(), 1);
    let plated = drilled(file(&files, "-PTH.drl")).len();
    let mut bare = board.clone();
    bare.holes.retain(|hole| !hole.plated);
    let without = bare.fabrication(&circuit, &catalogue).unwrap();
    assert_eq!(drilled(file(&without, "-PTH.drl")).len(), plated - 1);
    // The router laid nothing in the area kept free or in the room the
    // first hole keeps clear, and placing put nothing over either hole:
    // the check, which measures the copper itself, finds no fault.
    assert_eq!(board.faults(&circuit, &catalogue, None), Vec::new());
    assert!(
        !board
            .left(&circuit, &catalogue)
            .iter()
            .any(|left| left.what == "overlap" || left.what == "keepout"),
    );
    assert_eq!(
        board.fabrication_said(&circuit, &catalogue),
        Vec::<String>::new()
    );
    if let Some(said) = gerbv(&files, "made") {
        assert_eq!(said, Vec::<String>::new());
    }
}

#[test]
fn a_name_with_no_clear_room_is_left_out_and_said() {
    // A board no larger than the one pad on it, for the wire of a port:
    // its name has no room over the pad and none beside it.
    let (board, circuit, catalogue) = made();
    let mut crowded = board.clone();
    crowded.tracks.clear();
    crowded.vias.clear();
    crowded.holes.clear();
    crowded.texts.clear();
    for placed in &mut crowded.parts {
        if placed.port.as_deref() != Some("from") {
            placed.at = None;
        }
    }
    let at = crowded.parts.iter().find_map(|placed| placed.at).unwrap();
    crowded.outline = vec![
        [at[0] - 2_000, at[1] - 2_000],
        [at[0] + 2_000, at[1] - 2_000],
        [at[0] + 2_000, at[1] + 2_000],
        [at[0] - 2_000, at[1] + 2_000],
    ];
    let unplaced = print_is_clear(&crowded, &circuit, &catalogue);
    assert_eq!(unplaced, ["front: from", "back: from"]);
    // Nothing is printed in its place, and the file says which.
    let files = crowded.fabrication(&circuit, &catalogue).unwrap();
    for ending in ["-F_Silk.gbr", "-B_Silk.gbr"] {
        let about = &files
            .iter()
            .find(|file| file.ending == ending)
            .unwrap()
            .about;
        assert!(
            about.ends_with(
                "; not printed, for want of room clear of pads, holes, outlines and other \
                 names: from"
            ),
            "{about}"
        );
    }
    assert!(crowded.print("front").names.is_empty());
    assert!(Image::read(file(&files, "-B_Silk.gbr")).drawn.is_empty());
}

fn circuit_named(name: &str) -> Circuit {
    circuit(name)
}

/// A stage with a supply of hundreds of volts and a control, made up.
fn with_a_supply() -> Circuit {
    Circuit::from_json(
        &json!({
            "format": 1,
            "components": [
                { "ref": "R1", "kind": "resistor", "value": "100k", "pins": { "1": "ht", "2": "plate" } },
                { "ref": "R2", "kind": "resistor", "value": "100k", "pins": { "1": "plate", "2": "gnd" } },
                { "ref": "RV1", "kind": "potentiometer", "value": "1M",
                  "pins": { "1": "in", "2": "wiper", "3": "gnd" } },
                { "ref": "R3", "kind": "resistor", "value": "1M", "pins": { "1": "wiper", "2": "gnd" } },
            ],
            "nets": [{ "name": "gnd", "class": "ground" }, { "name": "ht", "class": "supply" }],
            "ports": [
                { "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } },
                { "name": "out", "kind": "output", "net": "plate",
                  "load": { "kind": "resistive", "resistance": "1M" } },
                { "name": "ht", "kind": "supply", "net": "ht", "voltage": "280" },
            ],
        })
        .to_string(),
    )
    .unwrap()
}

#[test]
fn a_pour_is_held_back_by_voltage_and_a_parts_own_metal_is_what_it_is_on() {
    use daudio_core::results::OperatingPoint;
    let circuit = with_a_supply();
    let change = |board: &Board, given: serde_json::Value| {
        board.changed_by(
            &serde_json::from_value::<Vec<BoardOp>>(given).unwrap(),
            &circuit,
            &[],
        )
    };
    let (board, _) = Board::started(&circuit, &[]).unwrap();
    let (board, said) = change(
        &board,
        json!([
            { "op": "outline", "points": [[0, 0], [80000, 0], [80000, 50000], [0, 50000]] },
            { "op": "footprint", "ref": "RV1", "footprint": "POT-16-30" },
            { "op": "place", "ref": "R1", "at": [20000, 15000] },
            { "op": "place", "ref": "R2", "at": [20000, 35000] },
            { "op": "place", "ref": "R3", "at": [20000, 44000] },
            { "op": "place", "ref": "RV1", "at": [60000, 35000] },
            { "op": "hole", "at": [40000, 25000], "drill": 3200, "clear": 1500 },
            { "op": "keepout", "name": "hv", "area": [30000, 2000, 50000, 8000], "why": "the supply's wire",
              "no_pour": true },
            { "op": "zone", "net": "gnd", "layer": "front" },
            { "op": "zone", "net": "ht", "layer": "back" },
        ]),
    )
    .unwrap();
    assert!(
        said.contains(
            &"nothing is to be placed in hv, and no pour comes into it: 20 by 6 mm at 30, 2 mm \
              (the supply's wire)"
                .to_owned()
        ),
        "{said:?}"
    );
    let rest = OperatingPoint {
        nets: [
            ("ht", 280.0),
            ("plate", 150.0),
            ("gnd", 0.0),
            ("in", 0.0),
            ("wiper", 0.0),
        ]
        .into_iter()
        .map(|(net, volts)| (net.to_owned(), volts))
        .collect(),
        ..OperatingPoint::default()
    };
    // 280 V asks 1.25 mm; the rules ask 0.25 mm between nets and 0.5 mm
    // to the edge.
    assert_eq!(board.spacing_asked(280.0).distance, 1250);
    let rules = board.rules.set();
    assert_eq!((rules.clearance, rules.edge), (250, 500));
    let layer = |board: &Board, rest: Option<&OperatingPoint>, ending: &str| {
        let files = board.fabrication_at(&circuit, &[], rest).unwrap();
        Image::read(file(&files, ending))
    };
    let at = |board: &Board, image: &Image, p: [f64; 2]| image.copper_at(in_file(board, p));
    // The ground's pour on the front, and the supply's on the back.
    let (front, back) = (
        layer(&board, Some(&rest), "-F_Cu.gbr"),
        layer(&board, Some(&rest), "-B_Cu.gbr"),
    );
    let (front_unrun, back_unrun) = (
        layer(&board, None, "-F_Cu.gbr"),
        layer(&board, None, "-B_Cu.gbr"),
    );
    // 0.75 mm from the supply's pad of R1: nearer than its 280 V ask of
    // the ground, farther than the rules' clearance.
    let by_the_pad = [14_020.0 - 750.0, 15_000.0];
    assert!(!at(&board, &front, by_the_pad));
    assert!(at(&board, &front_unrun, by_the_pad));
    // The supply's pour: 0.9 mm from the edge, 0.6 mm from what the
    // screw takes, 0.75 mm from the ground's pad of R2, and 0.9 mm from
    // the hole of RV1's bush, which is the chassis's.
    for near in [
        [900.0, 25_000.0],
        [40_000.0 + 1_600.0 + 1_500.0 + 600.0, 25_000.0],
        [25_080.0 + 900.0 + 750.0, 35_000.0],
        [60_000.0, 24_100.0 - 3_750.0 - 900.0],
    ] {
        assert!(!at(&board, &back, near), "{near:?}");
        assert!(at(&board, &back_unrun, near), "{near:?}");
    }
    // Far from everything both are poured.
    assert!(at(&board, &front, [45_000.0, 40_000.0]));
    assert!(at(&board, &back, [45_000.0, 40_000.0]));
    // No pour comes into the keep-out that says so, whatever is known;
    // one that does not say so is poured over.
    let in_it = [40_000.0, 5_000.0];
    for image in [&front, &back, &front_unrun, &back_unrun] {
        assert!(!at(&board, image, in_it), "{}", image.function);
    }
    let (over, _) = change(
        &board,
        json!([{ "op": "keepout", "name": "hv", "area": [30000, 2000, 50000, 8000], "no_pour": false }]),
    )
    .unwrap();
    assert!(at(&over, &layer(&over, Some(&rest), "-F_Cu.gbr"), in_it));
    // What was held back is said, and what could not be.
    assert_eq!(
        board.fabrication_said_at(&circuit, &[], Some(&rest)),
        [
            "the pour of gnd on the front is held back for its voltage, by what the check asks \
             of a track: up to 1.25 mm from other nets' copper (280 V from ht)",
            "the pour of gnd on the front is kept out of hv",
            "the pour of ht on the back is held back for its voltage, by what the check asks of \
             a track: up to 1.25 mm from other nets' copper (280 V from gnd), 1.25 mm from the \
             board's edge, 1.25 mm from what a screw in one of the board's holes takes, up to \
             1.25 mm from the parts' own metal (that of RV1)",
            "the pour of ht on the back is kept out of hv",
        ]
    );
    assert_eq!(
        board.fabrication_said_at(&circuit, &[], None),
        [
            "the pour of gnd on the front is kept out of hv",
            "the pour of ht on the back is held back from other copper by the rules' 0.25 mm \
             alone: nothing is known of its voltage, since the circuit was not run at rest; \
             `daudio board volts` says a net's",
        ]
    );
    // In KiCad a zone has one clearance: the most its voltage asks.
    let clearances = |text: &str| -> Vec<i64> {
        sexp(text)
            .all("zone")
            .map(|zone| zone.one("connect_pads").one("clearance").um(1))
            .collect()
    };
    assert_eq!(
        clearances(&board.kicad_at(&circuit, &[], Some(&rest)).unwrap()),
        [1250, 1250]
    );
    assert_eq!(clearances(&board.kicad(&circuit, &[]).unwrap()), [250, 250]);

    // A part's own metal. RV1 is behind the board with its bush through
    // it: its body is metal and so is the bush in its hole. Nothing says
    // what they are on, so they are the chassis's, and the supply's
    // tracks are held from them as from a screw.
    let faults = |board: &Board| -> Vec<String> {
        board
            .faults(&circuit, &[], Some(&rest))
            .into_iter()
            .filter(|fault| fault.rule == "creepage")
            .map(|fault| fault.text)
            .collect()
    };
    let (tracked, _) = change(
        &board,
        json!([
            { "op": "route", "net": "ht", "layer": "front",
              "points": [[14920, 15000], [14920, 20000], [50800, 20000]] },
            { "op": "route", "net": "ht", "layer": "back",
              "points": [[14920, 15000], [14920, 12000], [60000, 12000], [60000, 19500]] },
        ]),
    )
    .unwrap();
    assert_eq!(
        faults(&tracked),
        [
            "a track of ht is 0.55 mm from a mounting hole of RV1 (ht at 280 V at rest; the \
             metal of RV1 is taken to be on the chassis, at the ground's), which asks 1.25 mm \
             to it, at 60, 12 mm",
            "a track of ht is 0.4 mm from the metal body of RV1 (ht at 280 V at rest; the metal \
             of RV1 is taken to be on the chassis, at the ground's), which asks 1.25 mm to it, \
             at 14.92, 20 mm",
        ]
    );
    // The ground's pour lies under the body while that is the chassis's.
    let under = [56_000.0, 18_000.0];
    let beside = [51_500.0 - 700.0, 17_000.0];
    assert!(at(&board, &front, under) && at(&board, &front, beside));
    // Said to be on the supply, the tracks are at its own voltage and
    // the ground's pour is held back from it instead, under it and
    // about it; the supply's pour is no longer held from the bush.
    let (on_ht, said) = change(
        &tracked,
        json!([{ "op": "metal", "ref": "RV1", "net": "ht" }]),
    )
    .unwrap();
    assert_eq!(
        said,
        ["the metal of RV1 (its body, its mounting holes' screws, its lugs) is on ht"]
    );
    assert_eq!(faults(&on_ht), Vec::<String>::new());
    let front = layer(&on_ht, Some(&rest), "-F_Cu.gbr");
    assert!(!at(&on_ht, &front, under) && !at(&on_ht, &front, beside));
    assert!(
        on_ht
            .fabrication_said_at(&circuit, &[], Some(&rest))
            .contains(
                &"the pour of gnd on the front is held back for its voltage, by what the check \
                  asks of a track: up to 1.25 mm from other nets' copper (280 V from ht), up to \
                  1.25 mm from the parts' own metal (that of RV1)"
                    .to_owned()
            )
    );
    // Back to the chassis's; and a part with no metal has none to say.
    let (back_again, said) = change(&on_ht, json!([{ "op": "metal", "ref": "RV1" }])).unwrap();
    assert_eq!(
        said,
        ["the metal of RV1 is taken to be on the chassis, at the ground's"]
    );
    assert_eq!(faults(&back_again).len(), 2);
    assert_eq!(
        change(&board, json!([{ "op": "metal", "ref": "R1", "net": "ht" }]))
            .unwrap_err()
            .message,
        "R1 has the footprint AXIAL-10.16, which has no metal that is not a pad: no body of \
         metal and no mounting hole"
    );
    assert_eq!(
        change(
            &board,
            json!([{ "op": "metal", "ref": "RV1", "net": "nowhere" }])
        )
        .unwrap_err()
        .message,
        "the circuit has no net `nowhere`"
    );
    // The router lays the supply's track clear of the bush and the body.
    let (routed, _) = board
        .changed_by_at(
            &serde_json::from_value::<Vec<BoardOp>>(json!([
                { "op": "unzone", "net": "gnd" }, { "op": "unzone", "net": "ht" },
                { "op": "route_all" },
            ]))
            .unwrap(),
            &circuit,
            &[],
            Some(&rest),
        )
        .unwrap();
    assert_eq!(faults(&routed), Vec::<String>::new());
}

/// Two pours of different nets on one layer, in the files a maker gets.
/// The later does not lie on the earlier and join the two nets: the
/// earlier stops short of it. And what is cut away for the later is not
/// cut out of the earlier across the whole layer: far from the later
/// pour, the earlier still comes up to the pads of its own net.
#[test]
fn two_pours_on_a_layer_are_not_joined_and_one_is_not_cut_for_the_other() {
    let circuit = with_a_supply();
    let (board, _) = Board::started(&circuit, &[]).unwrap();
    let ops: Vec<BoardOp> = serde_json::from_value(json!([
        { "op": "outline", "points": [[0, 0], [80000, 0], [80000, 50000], [0, 50000]] },
        { "op": "place", "ref": "R2", "at": [20000, 35000] },
        { "op": "volts", "net": "ht", "volts": "280" },
        { "op": "zone", "net": "gnd", "layer": "front" },
        { "op": "zone", "net": "ht", "layer": "front",
          "outline": [[50000, 2000], [78000, 2000], [78000, 20000], [50000, 20000]] },
    ]))
    .unwrap();
    let (board, _) = board.changed_by(&ops, &circuit, &[]).unwrap();
    let files = board.fabrication(&circuit, &[]).unwrap();
    let image = Image::read(file(&files, "-F_Cu.gbr"));
    let at = |p: [f64; 2]| image.copper_at(in_file(&board, p));
    // Both are poured: well inside the supply's, and the ground's in
    // the open far from it.
    assert!(at([60_000.0, 10_000.0]) && at([40_000.0, 45_000.0]));
    // From the supply's pour outwards there is a gap with no copper
    // before the ground's begins: they are not one piece of copper.
    let gap = (1..=30)
        .map(|step| 50_000.0 - 100.0 * f64::from(step))
        .filter(|x| !at([*x, 10_000.0]))
        .count();
    assert!(gap >= 2, "{gap}");
    // R2's pad on the ground, 30 mm from the supply's pour: the
    // ground's pour still comes up to it, right beside its copper.
    assert!(at([25_080.0 + 900.0 + 400.0, 35_000.0]));
}

/// A pour as it is made can leave open what the whole pour joins: the
/// check says so, and two pours of different nets on a layer are held
/// apart.
#[test]
fn a_pour_that_no_longer_reaches_a_pad_is_said_and_two_pours_are_held_apart() {
    use daudio_core::results::OperatingPoint;
    let circuit = with_a_supply();
    let change = |board: &Board, given: serde_json::Value| {
        board
            .changed_by(
                &serde_json::from_value::<Vec<BoardOp>>(given).unwrap(),
                &circuit,
                &[],
            )
            .unwrap()
            .0
    };
    let (board, _) = Board::started(&circuit, &[]).unwrap();
    let board = change(
        &board,
        json!([
            { "op": "outline", "points": [[0, 0], [80000, 0], [80000, 50000], [0, 50000]] },
            { "op": "place", "ref": "R1", "at": [20000, 15000] },
            { "op": "place", "ref": "R2", "at": [20000, 35000] },
            { "op": "place", "ref": "R3", "at": [20000, 44000] },
            { "op": "place", "pad": "gnd", "at": [70000, 35000] },
            { "op": "zone", "net": "gnd", "layer": "front" },
        ]),
    );
    let rest = OperatingPoint {
        nets: [
            ("ht", 280.0),
            ("plate", 150.0),
            ("gnd", 0.0),
            ("in", 0.0),
            ("wiper", 0.0),
        ]
        .into_iter()
        .map(|(net, volts)| (net.to_owned(), volts))
        .collect(),
        ..OperatingPoint::default()
    };
    let pours = |board: &Board, rest: Option<&OperatingPoint>| -> Vec<String> {
        board
            .faults(&circuit, &[], rest)
            .into_iter()
            .filter(|fault| fault.rule == "pour")
            .map(|fault| fault.text)
            .collect()
    };
    // Whole, the pour joins the three pads of the ground, and so it
    // does as it is made: nothing is in its way.
    assert_eq!(pours(&board, None), Vec::<String>::new());
    assert_eq!(pours(&board, Some(&rest)), Vec::<String>::new());
    let unrouted = |board: &Board| {
        board
            .faults(&circuit, &[], Some(&rest))
            .iter()
            .any(|fault| fault.rule == "unrouted" && fault.about == "gnd")
    };
    assert!(!unrouted(&board));

    // The supply's track about a pad of the ground, open by 1.6 mm at
    // one side. By the rules' 0.25 mm the pour comes in through the
    // opening; held 1.25 mm from a track at 280 V it does not, and what
    // is left about the pad is an island. The connections still take
    // the pour as whole, so only this says that the pad is open.
    let boxed = change(
        &board,
        json!([
            { "op": "route", "net": "ht", "layer": "front",
              "points": [[34000, 33900], [34000, 31000], [22000, 31000], [22000, 39000],
                         [34000, 39000], [34000, 36100]] },
        ]),
    );
    assert_eq!(pours(&boxed, None), Vec::<String>::new());
    assert_eq!(
        pours(&boxed, Some(&rest)),
        [
            "the pour of gnd does not join R2.2 to the rest of gnd as it is made, held back \
             from other copper, the edge, holes and keep-outs (by the rules, and by voltage \
             where that is known and asks more): the copper of it that it is on is an island, \
             with no neck to the rest as wide as the least track, 0.25 mm. Lay a track to it, \
             or make room for the pour, at 25.08, 35 mm"
        ]
    );
    assert!(!unrouted(&boxed));
    // A track to it, and it is joined.
    let tracked = change(
        &boxed,
        json!([
            { "op": "route", "net": "gnd", "layer": "back",
              "points": [[25080, 35000], [25080, 44000]] },
        ]),
    );
    assert_eq!(pours(&tracked, Some(&rest)), Vec::<String>::new());

    // A keep-out that takes no pour, over a pad: no copper of the pour
    // reaches the pad at all.
    let kept = change(
        &board,
        json!([
            { "op": "keepout", "name": "wire", "area": [23000, 42000, 27000, 46000],
              "no_pour": true },
        ]),
    );
    assert_eq!(
        pours(&kept, None),
        [
            "the pour of gnd does not join R3.2 to the rest of gnd as it is made, held back \
             from other copper, the edge, holes and keep-outs (by the rules, and by voltage \
             where that is known and asks more): none of its copper reaches it. Lay a track to \
             it, or make room for the pour, at 25.08, 44 mm"
        ]
    );

    // A pour of the supply on the same layer, poured after the
    // ground's: the ground's gives way to it and is held from it by
    // what 280 V asks; by the rules' clearance where nothing is known.
    let two = change(
        &board,
        json!([
            { "op": "zone", "net": "ht", "layer": "front",
              "outline": [[50000, 2000], [78000, 2000], [78000, 20000], [50000, 20000]] },
        ]),
    );
    assert_eq!(pours(&two, Some(&rest)), Vec::<String>::new());
    let front = |rest: Option<&OperatingPoint>| {
        let files = two.fabrication_at(&circuit, &[], rest).unwrap();
        Image::read(file(&files, "-F_Cu.gbr"))
    };
    let (run, unrun) = (front(Some(&rest)), front(None));
    let at = |image: &Image, p: [f64; 2]| image.copper_at(in_file(&two, p));
    // Inside the supply's pour, 0.75 mm outside it, and 2 mm outside.
    let (inside, near, far) = (
        [60_000.0, 10_000.0],
        [49_250.0, 10_000.0],
        [48_000.0, 10_000.0],
    );
    assert!(at(&run, inside) && !at(&run, near) && at(&run, far));
    assert!(at(&unrun, inside) && at(&unrun, near) && at(&unrun, far));
    // Right at the supply's pour the ground's is gone either way.
    assert!(!at(&unrun, [49_900.0, 10_000.0]));
    let said = two.fabrication_said_at(&circuit, &[], Some(&rest));
    assert!(
        said.contains(
            &"the pour of gnd on the front gives way to the pour of ht, poured after it, \
              wherever the two would meet, and is held 1.25 mm from it: 280 V between them asks \
              that. What is cut away for the later pour is cut from the earlier too where it \
              reaches it. In the KiCad file the two have no order: give the pour of ht the \
              higher priority there"
                .to_owned()
        ),
        "{said:#?}"
    );
    let unsaid = two.fabrication_said_at(&circuit, &[], None);
    assert!(
        unsaid.iter().any(|note| note.contains(
            "is held 0.25 mm from it: the rules' clearance, since no voltage between them is \
             known that asks more"
        )),
        "{unsaid:#?}"
    );
    // In KiCad each zone's one clearance takes the other pour in.
    let clearances: Vec<i64> = sexp(&two.kicad_at(&circuit, &[], Some(&rest)).unwrap())
        .all("zone")
        .map(|zone| zone.one("connect_pads").one("clearance").um(1))
        .collect();
    assert_eq!(clearances, [1250, 1250]);

    // The grid the check works on and the files a maker gets are
    // painted from one list: away from the board's own copper, and but
    // for the cells at a pour's very edge, they agree everywhere.
    for (name, board, rest) in [
        ("boxed", &boxed, Some(&rest)),
        ("two", &two, Some(&rest)),
        ("two, not run", &two, None),
    ] {
        let files = board.fabrication_at(&circuit, &[], rest).unwrap();
        let image = Image::read(file(&files, "-F_Cu.gbr"));
        let poured = board.poured(&circuit, &[], rest).unwrap();
        assert!((poured.cell - 100.0).abs() < 1e-9);
        let copper = board.copper(&circuit, &[]);
        let (mut same, mut differ) = (0, 0);
        let mut y = 137.0;
        while y < 50_000.0 {
            let mut x = 119.0;
            while x < 80_000.0 {
                if copper
                    .iter()
                    .all(|piece| piece.layers & 1 == 0 || piece.away([x, y]) > 300.0)
                {
                    if image.copper_at(in_file(board, [x, y])) == poured.at(1, [x, y]) {
                        same += 1;
                    } else {
                        differ += 1;
                    }
                }
                x += 211.0;
            }
            y += 197.0;
        }
        assert!(
            same > 90_000 && differ * 200 < same,
            "{name}: {same} {differ}"
        );
    }
}
