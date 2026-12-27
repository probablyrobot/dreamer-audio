//! A painted box as the backend sees it: a wrapped painting's sides
//! joined to the top the right way round, held by drawing each panel
//! and looking at its pixels; the measure of the families of colour and
//! the brief held to it; words that cannot be read on a painting; and a
//! picture of pixels kept with the project.

use std::fs;

use daudio_core::circuit::Circuit;
use daudio_core::enclosure::paint;
use daudio_core::enclosure::{Enclosure, EnclosureOp};
use daudio_core::parts::{self, Part};
use daudio_core::scene::Picture;
use daudio_server::enclosure::{self, ART, keep_picture, seen};
use daudio_server::render;
use resvg::tiny_skia::Pixmap;
use serde_json::{Value, json};

fn overdrive() -> (Circuit, Vec<Part>) {
    let text = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/circuits/overdrive.json"
    ))
    .unwrap();
    (Circuit::from_json(&text).unwrap(), parts::seed())
}

fn made(circuit: &Circuit, catalogue: &[Part], from: &Enclosure, list: Value) -> Enclosure {
    let ops: Vec<EnclosureOp> = serde_json::from_value(list).unwrap();
    ops.iter().fold(from.clone(), |now, op| {
        now.changed_by(circuit, None, catalogue, op)
            .unwrap_or_else(|problem| panic!("{op:?}: {problem}"))
            .0
    })
}

fn boxed(circuit: &Circuit, catalogue: &[Part]) -> Enclosure {
    made(
        circuit,
        catalogue,
        &Enclosure::new(),
        json!([{ "op": "box", "name": "125B" }, { "op": "place_all" }]),
    )
}

/// A panel's artwork drawn at four pixels to a millimetre.
fn drawn(found: &Enclosure, panel: &str) -> Pixmap {
    let [w, h] = found.shape.as_ref().unwrap().panel(panel).unwrap();
    let sheet = Picture {
        svg: found.art_layer(panel).unwrap(),
        size: [f64::from(w) / 1000.0, f64::from(h) / 1000.0],
    };
    let png = render::png_of_sheet(&sheet, 4.0, 4000).unwrap();
    Pixmap::decode_png(&png.bytes).unwrap()
}

/// The family of the colour at a place on a panel, in millimetres.
fn at(pixels: &Pixmap, x: f64, y: f64) -> &'static str {
    let pixel = pixels.pixel((x * 4.0) as u32, (y * 4.0) as u32).unwrap();
    paint::family([pixel.red(), pixel.green(), pixel.blue()])
}

fn square(x: f64, y: f64, fill: &str) -> Value {
    json!({ "d": format!("M{x} {y}L{} {y}L{} {}L{x} {}Z", x + 10.0, x + 10.0, y + 10.0, y + 10.0),
            "fill": fill })
}

/// A 125B's top is 65.5 by 121.2 and its sides 39.8 deep: unfolded
/// about the top, the top's corner nearest the back and the left is at
/// 39.8, 39.8 of the sheet. A square laid on the sheet against each of
/// the top's edges is found on that side's panel where the box, folded
/// up again, has it: against the edge it shares with the top, at the
/// end that meets the same corner.
#[test]
fn a_wrapped_painting_meets_itself_at_every_edge_of_the_top() {
    let (circuit, catalogue) = overdrive();
    let found = made(
        &circuit,
        &catalogue,
        &boxed(&circuit, &catalogue),
        json!([{ "op": "art_wrap", "id": "all",
            "over": ["top", "front", "back", "left", "right"],
            "view": [0, 0, 145_100, 200_800], "source": "wrap.svg", "shapes": [
                { "d": "M0 0L145.1 0L145.1 200.8L0 200.8Z", "fill": "#c8102e" },
                // On the top, in its corner at the back and the left.
                square(39.8, 39.8, "#101010"),
                // Left of the top's left edge, at the back.
                square(29.8, 39.8, "#1030d0"),
                // Right of the top's right edge, at the front.
                square(105.3, 151.0, "#10a030"),
                // Above the top's back edge, at the left.
                square(39.8, 29.8, "#ffd800"),
                // Below the top's front edge, at the left.
                square(39.8, 161.0, "#ffffff"),
            ] }]),
    );
    let top = drawn(&found, "top");
    assert_eq!(at(&top, 5.0, 5.0), "black");
    assert_eq!(at(&top, 60.0, 5.0), "red");
    assert_eq!(at(&top, 5.0, 115.0), "red");

    // The left side as seen from outside: the back is at its left, and
    // its upper edge is the top's.
    let left = drawn(&found, "left");
    assert_eq!((left.width(), left.height()), (485, 159));
    assert_eq!(at(&left, 5.0, 5.0), "blue");
    assert_eq!(at(&left, 115.0, 5.0), "red");
    assert_eq!(at(&left, 5.0, 30.0), "red");

    // The right side from outside: the front is at its left.
    let right = drawn(&found, "right");
    assert_eq!(at(&right, 5.0, 5.0), "green");
    assert_eq!(at(&right, 115.0, 5.0), "red");
    assert_eq!(at(&right, 5.0, 30.0), "red");

    // The back from outside: the box's left is at its right.
    let back = drawn(&found, "back");
    assert_eq!(at(&back, 60.0, 5.0), "yellow");
    assert_eq!(at(&back, 5.0, 5.0), "red");
    assert_eq!(at(&back, 60.0, 30.0), "red");

    // The front from outside: the box's left is at its left.
    let front = drawn(&found, "front");
    assert_eq!(at(&front, 5.0, 5.0), "white");
    assert_eq!(at(&front, 60.0, 5.0), "red");
    assert_eq!(at(&front, 5.0, 30.0), "red");
}

/// How much of what is seen each family takes is counted on the
/// drawing, less what is under the things on the panel, and the brief's
/// dominant colour is held to it.
#[test]
fn the_families_of_colour_are_measured_and_the_brief_is_held_to() {
    let (circuit, catalogue) = overdrive();
    let bare = boxed(&circuit, &catalogue);
    // The top red, and its lowest quarter blue: where the footswitch
    // is, so a little less than a quarter of what is seen is blue.
    let painted = made(
        &circuit,
        &catalogue,
        &bare,
        json!([{ "op": "art", "id": "two", "panel": "top", "mark": { "kind": "painting",
            "view": [0, 0, 65_500, 121_200], "source": "two.svg", "shapes": [
                { "part": "sky", "d": "M0 0L65.5 0L65.5 121.2L0 121.2Z", "fill": "#c8102e" },
                { "part": "sea", "d": "M0 90.9L65.5 90.9L65.5 121.2L0 121.2Z", "fill": "#1030d0" },
            ] } }]),
    );
    let measured = seen(&painted);
    assert_eq!(measured.panels.len(), 1);
    let share = |name: &str| {
        measured
            .all
            .iter()
            .find(|(family, _)| *family == name)
            .map_or(0.0, |(_, share)| *share)
    };
    assert_eq!(measured.dominant().unwrap().0, "red");
    // Of 65.5 by 121.2 = 7939 mm², the three knobs, the lamp and the
    // footswitch hide some; the blue is 65.5 by 30.3 = 1985 mm² less
    // the footswitch's part. Within two hundredths of a quarter, and
    // under it.
    assert!((0.21..0.25).contains(&share("blue")), "{}", share("blue"));
    assert!(
        (share("red") + share("blue") - 1.0).abs() < 0.005,
        "{:?}",
        measured.all
    );
    assert!(measured.faults.is_empty() && measured.notes.is_empty());
    assert!(
        measured
            .text()
            .starts_with("of what is seen of the artwork: red 7"),
        "{}",
        measured.text()
    );

    // The brief asks for red: said to be so. For blue: wrong, with both
    // figures.
    let red = made(
        &circuit,
        &catalogue,
        &painted,
        json!([{ "op": "art_brief", "dominant": "red" }]),
    );
    let measured = seen(&red);
    assert!(measured.faults.is_empty(), "{:?}", measured.faults);
    assert!(
        measured.notes[0].starts_with("red takes most of what is seen, 7")
            && measured.notes[0].ends_with(" %, as the brief asks"),
        "{:?}",
        measured.notes
    );
    let blue = made(
        &circuit,
        &catalogue,
        &painted,
        json!([{ "op": "art_brief", "dominant": "blue" }]),
    );
    let measured = seen(&blue);
    assert_eq!(measured.faults.len(), 1);
    assert!(
        measured.faults[0].starts_with(
            "the brief asks for blue to take most of what is seen, and red does: red 7"
        ) && measured.faults[0].contains(" %, blue 2"),
        "{:?}",
        measured.faults
    );
    // And the check of the box says it, as it says everything else.
    let check = enclosure::checked(&blue, &circuit, None, &catalogue);
    assert!(
        check.faults.contains(&measured.faults[0]),
        "{:?}",
        check.faults
    );
    let check = enclosure::checked(&red, &circuit, None, &catalogue);
    assert!(!check.faults.iter().any(|fault| fault.contains("brief")));
    assert!(
        check
            .notes
            .iter()
            .any(|note| note.ends_with("as the brief asks"))
    );

    // A word in the painting's own red cannot be read on it; in cream
    // it can; and in red on a cream plate it can.
    let word = |colour: &str| {
        json!({ "op": "art", "id": "name", "panel": "top", "colour": colour, "mark":
            { "kind": "text", "at": [32_750, 75_000], "text": "DRIVE", "height": 4000 } })
    };
    let lost = made(&circuit, &catalogue, &painted, json!([word("#c8102e")]));
    let faults = seen(&lost).faults;
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(
        faults[0].starts_with("the text `name` cannot be read on the painting: 100 % of what is under it is too like its ink #c8102e"),
        "{faults:?}"
    );
    let read = made(&circuit, &catalogue, &painted, json!([word("#fff1c9")]));
    assert!(seen(&read).faults.is_empty(), "{:?}", seen(&read).faults);
    let plated = made(
        &circuit,
        &catalogue,
        &painted,
        json!([
            { "op": "art", "id": "plate", "panel": "top", "colour": "#fff1c9", "mark":
              { "kind": "rect", "at": [32_750, 73_000], "size": [30_000, 8000] } },
            word("#c8102e"),
        ]),
    );
    assert!(
        seen(&plated).faults.is_empty(),
        "{:?}",
        seen(&plated).faults
    );
}

/// A picture of pixels is kept in the project's `art/` under its hash,
/// placed by the same operation as any mark, held to the pixels to an
/// inch it comes to, and goes into the print file.
#[test]
fn a_picture_is_kept_with_the_project_and_held_to_its_resolution() {
    let (circuit, catalogue) = overdrive();
    let home = tempfile::tempdir().unwrap();
    let directory = home.path();
    enclosure::edit(
        directory,
        &circuit,
        &catalogue,
        &serde_json::from_value::<Vec<EnclosureOp>>(json!([
            { "op": "box", "name": "125B" }, { "op": "place_all" }
        ]))
        .unwrap(),
    )
    .unwrap();
    let picture = |across: u32, down: u32, colour: [u8; 3]| {
        let mut pixels = Pixmap::new(across, down).unwrap();
        pixels.fill(resvg::tiny_skia::Color::from_rgba8(
            colour[0], colour[1], colour[2], 255,
        ));
        pixels.encode_png().unwrap()
    };
    // 800 pixels over 65.5 mm are 310 to an inch.
    let fine = picture(800, 1480, [200, 16, 46]);
    let mark = keep_picture(directory, &fine, "red\u{7}.png").unwrap();
    let mark = serde_json::to_value(&mark).unwrap();
    let name = mark["file"].as_str().unwrap().to_owned();
    assert_eq!(name.len(), 20);
    assert!(name.ends_with(".png"));
    assert_eq!(mark["pixels"], json!([800, 1480]));
    // The name it came by is words only.
    assert_eq!(mark["source"], "red.png");
    assert_eq!(fs::read(directory.join(ART).join(&name)).unwrap(), fine);
    // The same picture again is the same file, and nothing else.
    keep_picture(directory, &fine, "again.png").unwrap();
    assert_eq!(fs::read_dir(directory.join(ART)).unwrap().count(), 1);

    let place = |mark: &Value| -> Result<Vec<String>, String> {
        let op: EnclosureOp = serde_json::from_value(
            json!({ "op": "art", "id": "photo", "panel": "top", "mark": mark }),
        )
        .unwrap();
        enclosure::edit(directory, &circuit, &catalogue, &[op]).map_err(|error| error.to_string())
    };
    assert_eq!(
        place(&mark).unwrap(),
        ["the image `photo` is on the top, under the rest"]
    );
    let kept = enclosure::kept(directory).unwrap();
    assert!((kept.ppi(&kept.artwork.marks[0]).unwrap() - 310.2).abs() < 0.5);
    let check = enclosure::checked(&kept, &circuit, None, &catalogue);
    assert!(check.faults.is_empty(), "{:?}", check.faults);
    // It is what is seen, and red.
    assert_eq!(seen(&kept).dominant().unwrap().0, "red");
    // And it is in the print file as a picture.
    let sheet = kept
        .art_sheet("top", daudio_core::enclosure::art::Process::Uv)
        .unwrap();
    assert!(sheet.svg.contains("<image") && sheet.svg.contains("data:image/png;base64,"));
    let pdf = render::pdf_full_size(&Picture {
        svg: sheet.svg.clone(),
        size: [65.5, 121.2],
    })
    .unwrap();
    assert!(
        pdf.windows(15).any(|part| part == b"/Subtype /Image"),
        "the print file has no picture in it"
    );

    // 200 pixels over the panel's 65.5 mm are 78 to an inch: wrong, with
    // what would do. Over 20 mm they are 254: noted.
    let coarse = picture(200, 370, [16, 48, 208]);
    let mark = serde_json::to_value(keep_picture(directory, &coarse, "blue.png").unwrap()).unwrap();
    place(&mark).unwrap();
    let kept = enclosure::kept(directory).unwrap();
    let check = enclosure::checked(&kept, &circuit, None, &catalogue);
    let fault = check
        .faults
        .iter()
        .find(|fault| fault.contains("photo"))
        .unwrap_or_else(|| panic!("{:?}", check.faults));
    assert!(fault.contains("78 pixels to an inch"), "{fault}");
    let mut small = mark.clone();
    small["at"] = json!([32_750, 80_000]);
    small["size"] = json!([20_000, 37_000]);
    place(&small).unwrap();
    let kept = enclosure::kept(directory).unwrap();
    let check = enclosure::checked(&kept, &circuit, None, &catalogue);
    assert!(
        !check.faults.iter().any(|fault| fault.contains("photo")),
        "{:?}",
        check.faults
    );
    assert!(
        check
            .notes
            .iter()
            .any(|note| note.contains("photo") && note.contains("254 pixels to an inch")),
        "{:?}",
        check.notes
    );

    // What is no picture is not kept, and a picture that is not there
    // is not placed.
    assert_eq!(
        keep_picture(directory, b"<svg/>", "drawing.png")
            .unwrap_err()
            .to_string(),
        "the file is not a PNG or a JPEG picture as one begins"
    );
    let mut absent = mark.clone();
    absent["file"] = json!("0123456789abcdef.png");
    assert_eq!(
        place(&absent).unwrap_err(),
        "the picture 0123456789abcdef.png is not in the project's `art/`: an image is brought \
         in with `daudio enclosure art image`"
    );
    // A file put there under a name that is not its hash is not read.
    fs::write(directory.join(ART).join("0123456789abcdef.png"), &coarse).unwrap();
    assert!(place(&absent).is_err());
    // A picture whose file has gone leaves the box readable, and the
    // check says it.
    fs::remove_file(directory.join(ART).join(mark["file"].as_str().unwrap())).unwrap();
    let kept = enclosure::kept(directory).unwrap();
    let check = enclosure::checked(&kept, &circuit, None, &catalogue);
    assert!(
        check
            .faults
            .iter()
            .any(|fault| fault.contains("photo") && fault.contains("art/")),
        "{:?}",
        check.faults
    );
}
