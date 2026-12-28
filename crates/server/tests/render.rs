//! Pictures of a circuit made by the backend's own code: no page, no
//! window.

mod common;

use std::fs;

use common::{Bench, git, path};
use daudio_core::circuit::Circuit;
use daudio_core::scene::{PAPER, Sheet};
use daudio_server::projects::Start;
use daudio_server::render;
use resvg::tiny_skia::Pixmap;

fn booster() -> String {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/circuits/booster.json"
    );
    fs::read_to_string(file).unwrap()
}

#[test]
fn a_circuit_becomes_a_png_and_a_pdf_without_a_window() {
    let circuit = Circuit::from_json(&booster()).unwrap();
    let sheet = Sheet {
        stage: None,
        palette: PAPER,
        title: None,
    };
    let picture = render::picture(&circuit, &sheet).unwrap();

    let png = render::png(&picture, 20.0, render::LONGEST).unwrap();
    assert_eq!(
        [png.width, png.height],
        [
            (picture.size[0] * 20.0).round() as u32,
            (picture.size[1] * 20.0).round() as u32
        ]
    );
    let pixels = Pixmap::decode_png(&png.bytes).unwrap();
    assert_eq!([pixels.width(), pixels.height()], [png.width, png.height]);
    // Paper all the way to the corners, and a drawing on it: dark ink in
    // a fair share of the pixels, but far from all.
    let paper = |x, y| {
        let pixel = pixels.pixel(x, y).unwrap();
        [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()] == [255; 4]
    };
    assert!(paper(0, 0) && paper(png.width - 1, png.height - 1));
    let inked = pixels
        .pixels()
        .iter()
        .filter(|pixel| pixel.red() < 100 && pixel.alpha() == 255)
        .count();
    let all = (png.width * png.height) as usize;
    assert!(inked > all / 200 && inked < all / 5, "{inked} of {all}");

    // Held to a longest side: the size an agent can take in.
    let small = render::png(&picture, 20.0, 300).unwrap();
    assert_eq!(small.width, 300);
    assert!(small.height < 300);

    let pdf = render::pdf(&picture).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(pdf.len() > 2000);
}

#[test]
fn a_circuit_whose_texts_hold_control_characters_is_still_a_picture() {
    // A drawing with a control character in it is no XML and is read by
    // nothing: every text of the file given some, the picture is made
    // and read all the same, by a reader that is not ours.
    fn spoil(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::String(text) => text.push_str("\u{1}\u{1b}<&\"\u{ffff}\n"),
            serde_json::Value::Array(items) => items.iter_mut().for_each(spoil),
            serde_json::Value::Object(fields) => fields.values_mut().for_each(spoil),
            _ => {}
        }
    }
    let whole: serde_json::Value = serde_json::from_str(&booster()).unwrap();
    // First only what is free text, so that the drawing is the booster's.
    let mut named = whole.clone();
    spoil(&mut named["name"]);
    for component in named["components"].as_array_mut().unwrap() {
        if let Some(part) = component.get_mut("part") {
            spoil(part);
        }
    }
    for control in named["controls"].as_array_mut().unwrap() {
        spoil(&mut control["name"]);
    }
    // Then every text there is, kinds and names of nets among them.
    let mut all = whole;
    spoil(&mut all);
    for value in [named, all] {
        let circuit = Circuit::from_json(&value.to_string()).unwrap();
        assert!(!circuit.problems().is_empty());
        let sheet = Sheet {
            stage: None,
            palette: PAPER,
            title: None,
        };
        let picture = render::picture(&circuit, &sheet).unwrap();
        let png = render::png(&picture, 20.0, render::LONGEST).unwrap();
        assert!(Pixmap::decode_png(&png.bytes).is_ok());
        assert!(render::pdf(&picture).unwrap().starts_with(b"%PDF-"));
    }
}

#[test]
fn the_title_block_names_the_project_the_commit_and_the_day() {
    let bench = Bench::empty();
    let store = bench.store();
    store.create_folder(&path("pedals")).unwrap();
    let project = store
        .create(&path("pedals"), "booster", &Start::Empty)
        .unwrap();
    let file = store.directory(&project).join("circuit.json");
    fs::write(&file, booster()).unwrap();
    let circuit = Circuit::from_json(&booster()).unwrap();
    let root = bench.projects.path();
    let head = || {
        git()
            .run(root, &["rev-parse", "--short", "HEAD"])
            .unwrap()
            .trim()
            .to_owned()
    };

    // Not committed yet: the commit it is on, and that it has changed.
    let block = render::title_block(&git(), &store, &project, &circuit, Some("Volume"));
    assert_eq!(block.title, "Booster");
    let words: Vec<&str> = block.lines.iter().map(|(word, _)| word.as_str()).collect();
    assert_eq!(words, ["project", "stage", "revision", "date"]);
    assert_eq!(block.lines[0].1, "pedals/booster");
    assert_eq!(block.lines[1].1, "Volume");
    assert_eq!(block.lines[2].1, format!("{}, changed since", head()));
    let date = &block.lines[3].1;
    assert!(
        date.len() == 10
            && date.chars().enumerate().all(|(at, letter)| match at {
                4 | 7 => letter == '-',
                _ => letter.is_ascii_digit(),
            }),
        "{date}"
    );

    git().run(root, &["add", "--all"]).unwrap();
    git().commit(root, "Add the booster").unwrap();
    assert_eq!(render::revision(&git(), &store, &project), Some(head()));
    let block = render::title_block(&git(), &store, &project, &circuit, None);
    assert_eq!(block.lines.len(), 3);
    assert_eq!(block.lines[1].1, head());

    // The same circuit in another project is at the same commit, but its
    // file is new.
    let other = store
        .create(&path("pedals"), "copy", &Start::Empty)
        .unwrap();
    fs::write(store.directory(&other).join("circuit.json"), booster()).unwrap();
    assert_eq!(
        render::revision(&git(), &store, &other),
        Some(format!("{}, changed since", head()))
    );
}

/// The same picture is the same PDF, byte for byte, however often it is
/// written: the writer numbers its objects in an order that is another
/// each time, and `settled` puts them in one. What it gives is still a
/// PDF as one is laid out: each line of its table says where an object
/// begins, and the table is where the file's end says.
#[test]
fn the_same_picture_is_the_same_pdf_every_time() {
    let circuit = Circuit::from_json(&booster()).unwrap();
    let sheet = Sheet {
        stage: None,
        palette: PAPER,
        title: None,
    };
    let picture = render::picture(&circuit, &sheet).unwrap();
    let first = render::pdf(&picture).unwrap();
    for _ in 0..8 {
        assert!(
            render::pdf(&picture).unwrap() == first,
            "the PDF is another"
        );
    }
    assert!(first.starts_with(b"%PDF-"));
    // The file's end is plain text: where its table is.
    let word = b"startxref";
    let end = first
        .windows(word.len())
        .rposition(|window| window == word)
        .unwrap();
    let table: usize = String::from_utf8_lossy(&first[end + word.len()..])
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(first[table..].starts_with(b"xref"));
    let text = String::from_utf8_lossy(&first[table..]);
    let lines: Vec<&str> = text.lines().collect();
    let count: usize = lines[1].split_whitespace().nth(1).unwrap().parse().unwrap();
    assert!(count > 5, "{count}");
    for (number, line) in lines[2..2 + count].iter().enumerate().skip(1) {
        let at: usize = line.split_whitespace().next().unwrap().parse().unwrap();
        let head = format!("{number} 0 obj");
        assert!(
            first[at..].starts_with(head.as_bytes()),
            "object {number} is not at {at}"
        );
    }
    // What is no PDF of that writer's is given back as it was.
    assert_eq!(render::settled(b"not a pdf"), b"not a pdf");
}
