//! Measurements: that what is measured of a circuit is kept with the
//! circuit's hash and the commit, that a change to the circuit shows in
//! the history, and that measuring what was measured writes nothing.
//! What the numbers themselves should be is in `known_answers.rs`.

mod common;

use std::fs;

use common::{Bench, git, path};
use daudio_core::measure::{Measurement, Targets};
use daudio_core::{ProjectPath, ServerInfo};
use daudio_server::client;
use daudio_server::projects::Start;
use daudio_server::sim::Ngspice;
use serde_json::{Value, json};

/// Whether there is an ngspice: without one the test is skipped with a
/// note, unless the tests that make a simulation are required.
fn ngspice() -> bool {
    if Ngspice::find().is_ok() {
        return true;
    }
    assert!(
        std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
        "DAUDIO_SIM_TESTS=required, and there is no ngspice"
    );
    eprintln!("skipped: there is no ngspice");
    false
}

/// A non-inverting op-amp stage: its gain is 1 + R2 / R1.
fn stage(feedback: &str) -> String {
    json!({
        "format": 1,
        "name": "Stage",
        "components": [
            { "ref": "R1", "kind": "resistor", "value": "10k", "pins": { "1": "gnd", "2": "m" } },
            { "ref": "R2", "kind": "resistor", "value": feedback, "pins": { "1": "m", "2": "out" } },
            { "ref": "R3", "kind": "resistor", "value": "1M", "pins": { "1": "in", "2": "gnd" } },
            { "ref": "U1", "kind": "opamp", "model": "OPAMP_AUDIO",
              "pins": { "+": "in", "-": "m", "v+": "vp", "v-": "vn", "out": "out" } },
        ],
        "nets": [{ "name": "gnd", "class": "ground" }],
        "ports": [
            { "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } },
            { "name": "out", "kind": "output", "net": "out",
              "load": { "kind": "resistive", "resistance": "10k" } },
            { "name": "V+", "kind": "supply", "net": "vp", "voltage": "15" },
            { "name": "V-", "kind": "supply", "net": "vn", "voltage": "-15" },
        ],
    })
    .to_string()
}

async fn measure(info: &ServerInfo, body: Value) -> Measurement {
    let answer = client::post(info, "/api/measure", &body)
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    serde_json::from_value(answer).unwrap()
}

async fn history(info: &ServerInfo) -> Vec<Measurement> {
    let answer = client::get(info, "/api/measure/history?project=stage")
        .await
        .unwrap();
    serde_json::from_value(answer["measurements"].clone()).unwrap()
}

fn gain(measurement: &Measurement) -> f64 {
    measurement.value("gain").unwrap().value
}

#[tokio::test]
async fn a_circuit_is_measured_changed_and_measured_again_and_both_are_in_the_history() {
    if !ngspice() {
        return;
    }
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "stage", &Start::Empty)
        .unwrap();
    fs::write(store.directory(&made).join("circuit.json"), stage("47k")).unwrap();
    let root = bench.projects.path();
    let head = || {
        git()
            .run(root, &["rev-parse", "HEAD"])
            .unwrap()
            .trim()
            .to_owned()
    };
    let server = bench.start().await;
    let info = server.info().clone();
    let database = root.join("bench.sqlite");
    let wanted =
        json!({ "project": "stage", "quantities": ["gain", "clipping", "supply_current"] });

    // Nothing was measured yet.
    assert_eq!(history(&info).await, Vec::new());

    // The stage as it was made: 1 + 47k / 10k is 15.12 dB. The project
    // is not committed yet, so it is the first commit and changed since.
    let first = measure(&info, wanted.clone()).await;
    assert!((gain(&first) - 15.12).abs() < 0.01, "{first:?}");
    assert_eq!(first.serial, Some(1));
    assert_eq!(first.revision, head());
    assert!(first.changed);
    assert_eq!(first.circuit.len(), 32);
    assert_eq!(
        first
            .values
            .iter()
            .map(|value| value.quantity.as_str())
            .collect::<Vec<_>>(),
        // And what went in, which nothing here states: it is said
        // with whatever is asked for, in its place among them.
        ["gain", "input_level", "clipping", "supply_current"]
    );

    // Measured again as it is, nothing is written: the same entry, and
    // the same bytes in the database.
    let before = fs::read(&database).unwrap();
    let again = measure(&info, wanted.clone()).await;
    assert_eq!(again, first);
    assert_eq!(fs::read(&database).unwrap(), before);

    // Committed as it is, the entry takes the commit that has it.
    git().run(root, &["add", "--all"]).unwrap();
    git().commit(root, "The stage").unwrap();
    let committed = head();
    let settled = measure(&info, wanted.clone()).await;
    assert_eq!(settled.serial, Some(1));
    assert_eq!(settled.revision, committed);
    assert!(!settled.changed);
    assert_eq!(settled.day, first.day);
    // And then stays as it is, whatever is committed after. The note
    // itself is a change to the database, and a rightful one: the
    // backend sees the file a moment later and takes its words into the
    // search index. That is waited for, so that what is compared is the
    // database before and after the measurement and nothing else.
    fs::write(
        root.join("projects/stage/notes.md"),
        "A note about quietness.\n",
    )
    .unwrap();
    git().run(root, &["add", "--all"]).unwrap();
    git().commit(root, "A note").unwrap();
    let mut indexed = false;
    for _ in 0..200 {
        let found = client::get(&info, "/api/search?q=quietness").await.unwrap();
        indexed = found["hits"]
            .as_array()
            .is_some_and(|hits| !hits.is_empty());
        if indexed {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(indexed, "the note was never indexed");
    let before = fs::read(&database).unwrap();
    assert_eq!(measure(&info, wanted.clone()).await.revision, committed);
    assert_eq!(fs::read(&database).unwrap(), before);

    // A value is changed, as a change to a circuit is made: the feedback
    // resistor to 100k, and the gain to 1 + 100k / 10k, 20.83 dB.
    let noted = head();
    client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "project": "stage",
                 "ops": [{ "op": "set", "ref": "R2", "field": "value", "value": "100k" }] }),
    )
    .await
    .unwrap();
    let second = measure(&info, wanted.clone()).await;
    assert!((gain(&second) - 20.83).abs() < 0.01, "{second:?}");
    assert_eq!(second.serial, Some(2));
    assert_ne!(second.circuit, first.circuit);
    assert_eq!(second.revision, noted);
    assert!(second.changed);
    // More gain from the same supplies: it clips at a lower level.
    let clipping = |measurement: &Measurement| measurement.value("clipping").unwrap().value;
    let ratio = clipping(&first) / clipping(&second);
    assert!((ratio - 11.0 / 5.7).abs() < 0.02, "{ratio}");

    // Both are in the history, the older first, as they were kept.
    let kept = history(&info).await;
    assert_eq!(kept, [settled.clone(), second.clone()]);
    assert!(
        kept[0].heading().starts_with("#1 circuit "),
        "{}",
        kept[0].heading()
    );

    // Other conditions are another entry of the same circuit; more
    // quantities under the same are the same entry, filled in.
    let turned = measure(
        &info,
        json!({ "project": "stage", "quantities": ["gain"],
                "conditions": { "frequency": "100kHz" } }),
    )
    .await;
    assert_eq!(turned.serial, Some(3));
    assert_eq!(turned.circuit, second.circuit);
    assert!(gain(&turned) < gain(&second) - 0.1, "{turned:?}");
    let more = measure(&info, json!({ "project": "stage", "quantities": ["thd"] })).await;
    assert_eq!(more.serial, Some(2));
    let kept = history(&info).await;
    assert_eq!(kept.len(), 3);
    assert_eq!(
        kept[1]
            .values
            .iter()
            .map(|value| value.quantity.as_str())
            .collect::<Vec<_>>(),
        ["gain", "thd", "input_level", "clipping", "supply_current"]
    );

    // The circuit as a commit has it is measured from that commit, and
    // is the entry there already was for it.
    let old = measure(
        &info,
        json!({ "project": "stage", "quantities": ["gain"], "commit": committed }),
    )
    .await;
    assert_eq!(old.serial, Some(1));
    assert_eq!(gain(&old), gain(&first));
    for (commit, said) in [
        ("--output=/tmp/x", "is not a commit"),
        ("HEAD..main", "is not a commit"),
        ("0000000000", "there is no commit `0000000000`"),
    ] {
        let refused = client::post(
            &info,
            "/api/measure",
            &json!({ "project": "stage", "commit": commit }),
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(refused.contains(said), "{commit}: {refused}");
    }
    // The first commit of the repository had no such project.
    let first_commit = git()
        .run(root, &["rev-list", "--max-parents=0", "HEAD"])
        .unwrap();
    let refused = client::post(
        &info,
        "/api/measure",
        &json!({ "project": "stage", "commit": first_commit.trim() }),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(refused.contains("has no circuit for stage"), "{refused}");

    // What cannot be: a quantity there is none of, and conditions that
    // say two things.
    for (body, said) in [
        (
            json!({ "project": "stage", "quantities": ["loudness"] }),
            "is not something that is measured",
        ),
        (
            json!({ "project": "stage", "conditions": { "level": "1V", "power": "1W" } }),
            "give one of them",
        ),
    ] {
        let refused = client::post(&info, "/api/measure", &body)
            .await
            .unwrap_err()
            .to_string();
        assert!(refused.contains(said), "{refused}");
    }

    // The history goes where the project goes.
    client::post(
        &info,
        "/api/projects/op",
        &json!({ "op": "rename", "path": "stage", "name": "booster" }),
    )
    .await
    .unwrap();
    let moved: Vec<Measurement> = serde_json::from_value(
        client::get(&info, "/api/measure/history?project=booster")
            .await
            .unwrap()["measurements"]
            .clone(),
    )
    .unwrap();
    assert_eq!(moved.len(), 3);
    assert_eq!(moved[0].project, path("booster"));
    assert_eq!(moved[1].values, kept[1].values);

    server.shutdown().await.unwrap();
    // And is still there for whoever opens the database after.
    let repository = daudio_server::projects::Repository::open(root)
        .unwrap()
        .unwrap();
    let read = daudio_server::measure::history_of(&repository, &path("booster")).unwrap();
    assert_eq!(read, moved);
    let _ = Targets::empty();
}
