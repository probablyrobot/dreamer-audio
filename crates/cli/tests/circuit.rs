//! `daudio circuit check` and `format`, on files in a temporary directory.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

fn daudio(home: &TempDir, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_daudio"))
        .args(arguments)
        .current_dir(home.path())
        .env("HOME", home.path())
        .env("DAUDIO_CONFIG_DIR", home.path().join("config"))
        .output()
        .unwrap()
}

fn fixture(name: &str) -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/circuits")
        .join(name);
    fs::read_to_string(file).unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn check_says_what_is_wrong_and_exits_1() {
    let home = TempDir::new().unwrap();
    fs::write(home.path().join("good.json"), fixture("overdrive.json")).unwrap();
    fs::write(home.path().join("bad.json"), fixture("broken/several.json")).unwrap();
    fs::write(
        home.path().join("torn.json"),
        fixture("broken/not-json.json"),
    )
    .unwrap();

    let good = daudio(&home, &["circuit", "check", "good.json"]);
    assert!(good.status.success());
    assert_eq!(
        text(&good.stdout),
        "good.json: ok, 36 components on 23 nets\n"
    );

    let all = daudio(
        &home,
        &[
            "circuit",
            "check",
            "good.json",
            "bad.json",
            "torn.json",
            "gone.json",
        ],
    );
    assert_eq!(all.status.code(), Some(1));
    let said = text(&all.stdout);
    assert!(
        said.contains("bad.json: R2.kind: \"resistr\" is not a kind of component"),
        "{said}"
    );
    assert!(said.contains("bad.json: Q1.pins.e: left open"), "{said}");
    assert!(said.contains("torn.json: EOF while parsing"), "{said}");
    assert!(said.contains("gone.json: No such file"), "{said}");
}

#[test]
fn format_rewrites_only_what_is_not_tidy_and_leaves_what_it_cannot_read() {
    let home = TempDir::new().unwrap();
    let tidy = fixture("booster.json");
    // The same circuit as a generic JSON writer would lay it out.
    let value: serde_json::Value = serde_json::from_str(&tidy).unwrap();
    let loose = serde_json::to_string_pretty(&value).unwrap();
    assert_ne!(loose, tidy);
    fs::write(home.path().join("loose.json"), &loose).unwrap();
    fs::write(home.path().join("tidy.json"), &tidy).unwrap();
    let torn = fixture("broken/not-json.json");
    fs::write(home.path().join("torn.json"), &torn).unwrap();

    let check = daudio(
        &home,
        &["circuit", "format", "--check", "loose.json", "tidy.json"],
    );
    assert_eq!(check.status.code(), Some(1));
    assert_eq!(text(&check.stdout), "loose.json: would be rewritten\n");
    assert_eq!(
        fs::read_to_string(home.path().join("loose.json")).unwrap(),
        loose
    );

    let format = daudio(
        &home,
        &["circuit", "format", "loose.json", "tidy.json", "torn.json"],
    );
    assert_eq!(format.status.code(), Some(1));
    assert_eq!(text(&format.stdout), "loose.json: rewritten\n");
    assert!(text(&format.stderr).contains("torn.json: EOF while parsing"));
    assert_eq!(
        fs::read_to_string(home.path().join("loose.json")).unwrap(),
        tidy
    );
    assert_eq!(
        fs::read_to_string(home.path().join("torn.json")).unwrap(),
        torn
    );

    let again = daudio(
        &home,
        &["circuit", "format", "--check", "loose.json", "tidy.json"],
    );
    assert!(again.status.success());
}
