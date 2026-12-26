//! A project's board through the backend: started from its circuit,
//! changed by operations, written whole and only when it changed, the
//! pages told, and what is left to do following the circuit.

mod common;

use std::fs;

use common::{Bench, connect, event_where, path};
use daudio_core::board::Board;
use daudio_core::{Event, ProjectPath};
use daudio_server::client;
use daudio_server::projects::Start;
use serde_json::{Value, json};

fn fixture(name: &str) -> String {
    let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
    fs::read_to_string(format!("{directory}{name}")).unwrap()
}

fn texts(left: &Value, what: &str) -> Vec<String> {
    left.as_array()
        .unwrap()
        .iter()
        .filter(|item| item["what"] == what)
        .map(|item| item["text"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn a_board_is_started_changed_and_follows_its_circuit() {
    let bench = Bench::empty();
    let store = bench.store();
    let booster = store
        .create(&ProjectPath::root(), "booster", &Start::Empty)
        .unwrap();
    let directory = store.directory(&booster);
    fs::write(
        directory.join("circuit.json"),
        fixture("circuits/booster.json"),
    )
    .unwrap();
    let file = directory.join("board.json");
    let server = bench.start().await;
    let info = server.info().clone();
    let mut socket = connect(&server).await;
    let get = || client::get(&info, "/api/board?project=booster");
    let edit = |ops: Value| {
        let info = info.clone();
        async move {
            client::post(
                &info,
                "/api/board/edit",
                &json!({ "project": "booster", "ops": ops }),
            )
            .await
        }
    };

    // No board yet: that is said, and nothing is made by asking.
    assert_eq!(
        get().await.unwrap(),
        json!({ "project": "booster", "exists": false })
    );
    let none = edit(json!([{ "op": "fill" }]))
        .await
        .unwrap_err()
        .to_string();
    assert!(none.contains("the project has no board yet"), "{none}");
    assert!(!file.exists());

    // Started from the circuit: the board the fixture has, with a
    // rectangle for its edge.
    let made = client::post(
        &info,
        "/api/board/start",
        &json!({ "project": "booster", "size": [60000, 40000] }),
    )
    .await
    .unwrap();
    assert_eq!(made["project"], "booster");
    assert_eq!(made["changed"], true);
    let changes = made["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 13);
    assert_eq!(changes[3], "Q1 (npn, 2N5088) has the footprint TO-92");
    assert_eq!(
        changes[12],
        "the board's outline has 4 corners and fits in 60 by 40 mm"
    );
    assert_eq!(made["problems"], json!([]));
    let written = fs::read_to_string(&file).unwrap();
    let mut expected = Board::from_json(&fixture("boards/booster.json")).unwrap();
    expected.outline = vec![[0, 0], [60000, 0], [60000, 40000], [0, 40000]];
    assert_eq!(written, expected.to_json());
    // The pages are told whose board changed.
    let told = event_where(&mut socket, |event| {
        matches!(event, Event::BoardChanged { .. })
    })
    .await;
    assert_eq!(
        told,
        Event::BoardChanged {
            project: path("booster")
        }
    );
    // A second start is refused: there is one.
    let again = client::post(&info, "/api/board/start", &json!({ "project": "booster" }))
        .await
        .unwrap_err()
        .to_string();
    assert!(again.contains("the project has a board already"), "{again}");

    // Read back: every part has a footprint, nothing has a place.
    let view = get().await.unwrap();
    assert_eq!(view["exists"], true);
    assert_eq!(view["board"]["parts"].as_array().unwrap().len(), 12);
    assert_eq!(texts(&view["left"], "footprint"), Vec::<String>::new());
    assert_eq!(texts(&view["left"], "place").len(), 12);
    assert_eq!(view["pads"], json!([]));
    assert!(
        view["summary"]
            .as_str()
            .unwrap()
            .starts_with("board: 60 by 40 mm, 2 copper layers")
    );

    // A change says what it did; the same again changes nothing and
    // does not touch the file.
    let ops = json!([{ "op": "footprint", "ref": "R1", "footprint": "AXIAL-12.7" }]);
    let changed = edit(ops.clone()).await.unwrap();
    assert_eq!(
        changed["changes"],
        json!(["R1 has the footprint AXIAL-12.7 (it had AXIAL-10.16)"])
    );
    assert_eq!(changed["changed"], true);
    let modified = fs::metadata(&file).unwrap().modified().unwrap();
    let same = edit(ops).await.unwrap();
    assert_eq!(same["changes"], json!([]));
    assert_eq!(same["changed"], false);
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), modified);
    // No leftover of the write beside it.
    let beside: Vec<String> = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("board") && name != "board.json")
        .collect();
    assert_eq!(beside, Vec::<String>::new());

    // What cannot be done is refused whole, with the operation named.
    let before = fs::read_to_string(&file).unwrap();
    let refused = edit(json!([
        { "op": "layers", "layers": 4 },
        { "op": "footprint", "ref": "R1", "footprint": "AXIAL-11" },
    ]))
    .await
    .unwrap_err()
    .to_string();
    assert!(
        refused.contains("footprint (2): there is no footprint `AXIAL-11`"),
        "{refused}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), before);

    // The circuit gains a part and loses one: the board has work to do,
    // and is not changed by that.
    client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "project": "booster", "ops": [
            { "op": "add", "kind": "resistor", "ref": "R3", "value": "1k",
              "pins": { "1": "out", "2": "gnd" } },
            { "op": "remove", "ref": "C3" },
        ] }),
    )
    .await
    .unwrap();
    let view = get().await.unwrap();
    assert_eq!(
        texts(&view["left"], "footprint"),
        ["R3 (resistor, 1k) has no footprint: it is not on the board"]
    );
    assert_eq!(
        texts(&view["left"], "gone"),
        ["C3 is on the board, and the circuit no longer has it"]
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    let settled = edit(json!([{ "op": "fill" }, { "op": "prune" }]))
        .await
        .unwrap();
    assert_eq!(
        settled["changes"],
        json!([
            "R3 (resistor, 1k) has the footprint AXIAL-10.16",
            "C3 is off the board"
        ])
    );
    assert_eq!(texts(&settled["left"], "footprint"), Vec::<String>::new());
    assert_eq!(texts(&settled["left"], "gone"), Vec::<String>::new());

    // A file with places, written by hand: its pads have their nets and
    // the connections still to make are lines between them.
    let mut placed = Board::from_json(&fs::read_to_string(&file).unwrap()).unwrap();
    for (index, part) in placed.parts.iter_mut().enumerate() {
        part.at = Some([5000 + 4500 * i32::try_from(index).unwrap(), 20000]);
    }
    fs::write(&file, placed.to_json()).unwrap();
    let view = get().await.unwrap();
    assert_eq!(texts(&view["left"], "place"), Vec::<String>::new());
    let pads = view["pads"].as_array().unwrap();
    let base = pads
        .iter()
        .find(|pad| pad["pins"] == json!(["Q1.b"]))
        .unwrap();
    assert_eq!(base["of"], "Q1");
    // A 2N5088 has its emitter first: the base is the middle pad.
    assert_eq!(base["pad"], "2");
    assert_eq!(base["net"], "b");
    let wires = view["airwires"].as_array().unwrap();
    assert!(wires.iter().any(|wire| wire["net"] == "gnd"), "{wires:?}");
    // Each of the booster's seven nets is in pieces.
    assert_eq!(
        texts(&view["left"], "unrouted").len(),
        7,
        "{}",
        view["left"]
    );

    // A file that is not a board is said to be one, not replaced.
    fs::write(&file, "{\"format\": 1, \"copper\": []}").unwrap();
    let unreadable = get().await.unwrap_err().to_string();
    assert!(
        unreadable.contains("the board file cannot be read: unknown field `copper`"),
        "{unreadable}"
    );
    let unreadable = edit(json!([{ "op": "fill" }]))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        unreadable.contains("the board file cannot be read"),
        "{unreadable}"
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\"format\": 1, \"copper\": []}"
    );

    // The footprints that come with the app.
    let shipped = client::get(&info, "/api/board/footprints").await.unwrap();
    assert!(shipped["footprints"].as_array().unwrap().len() >= 50);
    server.shutdown().await.unwrap();
}
