//! Changing a circuit through the backend: operations in, the file
//! written whole, the pages told, and undo.

mod common;

use std::fs;

use common::{Bench, connect, event_where, path};
use daudio_core::{Event, ProjectPath};
use daudio_server::client;
use daudio_server::projects::Start;
use serde_json::{Value, json};

fn fixture(name: &str) -> String {
    let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/circuits/");
    fs::read_to_string(format!("{directory}{name}")).unwrap()
}

#[tokio::test]
async fn a_circuit_is_built_changed_and_undone_through_the_backend() {
    let bench = Bench::empty();
    let store = bench.store();
    let booster = store
        .create(&ProjectPath::root(), "booster", &Start::Empty)
        .unwrap();
    store
        .create(&ProjectPath::root(), "other", &Start::Empty)
        .unwrap();
    let file = store.directory(&booster).join("circuit.json");
    let server = bench.start().await;
    let info = server.info().clone();
    let mut socket = connect(&server).await;

    // No project is selected, and none is named.
    let ops: Value = serde_json::from_str(&fixture("built/booster.ops.json")).unwrap();
    let nowhere = client::post(&info, "/api/circuit/edit", &json!({ "ops": ops })).await;
    assert!(
        nowhere
            .unwrap_err()
            .to_string()
            .starts_with("no project is selected")
    );

    // The whole booster as one change, to a project by name.
    let made = client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "project": "booster", "ops": ops }),
    )
    .await
    .unwrap();
    assert_eq!(made["project"], "booster");
    assert_eq!(made["changes"].as_array().unwrap().len(), 29);
    assert_eq!(made["problems"], json!([]));
    assert_eq!(made["changed"], true);
    assert_eq!(fs::read_to_string(&file).unwrap(), fixture("booster.json"));
    // The pages are told which circuit changed.
    let told = event_where(&mut socket, |event| {
        matches!(event, Event::CircuitChanged { .. })
    })
    .await;
    assert_eq!(
        told,
        Event::CircuitChanged {
            project: path("booster")
        }
    );

    // The selected project is the one meant when none is named.
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "booster" }),
    )
    .await
    .unwrap();
    let set = json!({ "ops": [{ "op": "control", "ref": "RV1", "setting": 0.2 }] });
    let made = client::post(&info, "/api/circuit/edit", &set)
        .await
        .unwrap();
    assert_eq!(made["changes"], json!(["RV1 (Volume) is at 0.2"]));
    // The same again changes nothing, writes nothing, and is not a step.
    let again = client::post(&info, "/api/circuit/edit", &set)
        .await
        .unwrap();
    assert_eq!(again["changed"], false);

    let summary = client::get(&info, "/api/circuit/summary").await.unwrap();
    assert!(
        summary["text"]
            .as_str()
            .unwrap()
            .contains("\n  RV1 Volume: 0.2\n")
    );
    let one = client::get(&info, "/api/circuit/summary?item=RV1")
        .await
        .unwrap();
    assert!(
        one["text"]
            .as_str()
            .unwrap()
            .contains("  control: Volume at 0.2\n")
    );

    // Undo is per project: the other project has nothing to take back.
    let other = client::post(&info, "/api/circuit/undo", &json!({ "project": "other" })).await;
    assert!(
        other
            .unwrap_err()
            .to_string()
            .starts_with("there is nothing to undo")
    );
    let undone = client::post(&info, "/api/circuit/undo", &json!({}))
        .await
        .unwrap();
    assert_eq!(undone["changes"], json!(["RV1 (Volume) is at 0.2"]));
    assert_eq!(fs::read_to_string(&file).unwrap(), fixture("booster.json"));
    // Back to the empty project, and forward again.
    client::post(&info, "/api/circuit/undo", &json!({}))
        .await
        .unwrap();
    assert!(!fs::read_to_string(&file).unwrap().contains("\"ref\""));
    client::post(&info, "/api/circuit/redo", &json!({}))
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), fixture("booster.json"));

    // A refused batch leaves the file as it was, byte for byte.
    let bad = json!({ "ops": [
        { "op": "set", "ref": "R1", "field": "value", "value": "1M" },
        { "op": "connect", "ref": "Q1", "pin": "x", "net": "b" },
    ] });
    let refused = client::post(&info, "/api/circuit/edit", &bad)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        refused.starts_with("change 2 of 2 (connect): an NPN transistor has no pin \"x\""),
        "{refused}"
    );
    assert!(refused.ends_with("(422 Unprocessable Entity)"), "{refused}");
    assert_eq!(fs::read_to_string(&file).unwrap(), fixture("booster.json"));
    // Something that is not an operation is refused before anything runs.
    let unknown = json!({ "ops": [{ "op": "explode", "ref": "R1" }] });
    assert!(
        client::post(&info, "/api/circuit/edit", &unknown)
            .await
            .is_err()
    );

    // A file that is not a circuit is not written over.
    fs::write(&file, "{\"format\": 1, \"components\": [").unwrap();
    let unreadable = client::post(&info, "/api/circuit/edit", &set)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        unreadable.starts_with("the circuit cannot be read: "),
        "{unreadable}"
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\"format\": 1, \"components\": ["
    );

    // Like every other route, these need the token.
    let bare = reqwest::Client::new()
        .post(format!("{}/api/circuit/edit", info.base_url()))
        .json(&set)
        .send()
        .await
        .unwrap();
    assert_eq!(bare.status(), 401);
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_file_with_a_rotation_that_is_none_and_a_place_off_the_sheet_is_drawn_and_said() {
    // Whatever can be read is drawn, valid or not: a rotation past a
    // whole turn, mirrored too, and a place as far as a number goes,
    // each of which once ended the request.
    let bench = Bench::empty();
    let store = bench.store();
    let booster = store
        .create(&ProjectPath::root(), "booster", &Start::Empty)
        .unwrap();
    let text = fixture("booster.json");
    let spoiled = text
        .replacen(
            "\"at\": [12, 20]",
            "\"at\": [2147483647, -2147483648], \"rot\": 360",
            1,
        )
        .replacen(
            "\"at\": [26, 17]",
            "\"at\": [26, 17], \"rot\": 450, \"mirror\": true",
            1,
        );
    assert_ne!(spoiled, text);
    assert!(
        spoiled.contains("\"rot\": 450"),
        "the fixture's places moved"
    );
    fs::write(store.directory(&booster).join("circuit.json"), spoiled).unwrap();
    let server = bench.start().await;
    let info = server.info().clone();

    for sheet in ["staged", "single"] {
        let answer = client::get(
            &info,
            &format!("/api/circuit?project=booster&sheet={sheet}"),
        )
        .await
        .unwrap();
        assert_eq!(answer["error"], Value::Null, "{sheet}");
        let said: Vec<&str> = answer["problems"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|problem| problem["message"].as_str())
            .collect();
        for wanted in [
            "360 is not a rotation; use 0, 90, 180 or 270",
            "450 is not a rotation; use 0, 90, 180 or 270",
            "(2147483647, -2147483648) is off the sheet; a place is within 1000000 of the origin \
             either way",
        ] {
            assert!(
                said.contains(&wanted),
                "{sheet}: no \"{wanted}\" in {said:#?}"
            );
        }
        // Drawn, with the thing that is off the sheet at its edge.
        let bounds = answer["scene"]["bounds"].as_array().unwrap();
        assert!(
            bounds
                .iter()
                .all(|edge| edge.as_f64().is_some_and(|edge| edge.abs() < 1_000_100.0)),
            "{sheet}: {bounds:?}"
        );
        assert!(!answer["scene"]["items"].as_array().unwrap().is_empty());
    }
    // And the file is as it was written: looking changed nothing.
    let kept = fs::read_to_string(store.directory(&booster).join("circuit.json")).unwrap();
    assert!(kept.contains("\"rot\": 450"));
}
