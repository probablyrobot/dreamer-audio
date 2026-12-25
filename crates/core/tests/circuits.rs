//! The circuit files in `fixtures/circuits/`: the reference circuits are
//! valid and written the one way; every broken file says what is wrong
//! with it; and the schema agrees with the code.

use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::circuit::{
    Circuit, FORMAT, LOAD_KINDS, NET_CLASSES, PORT_KINDS, SOURCE_KINDS, kinds,
};
use serde_json::Value;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/circuits")
}

fn read(name: &str) -> (String, Circuit) {
    let text = fs::read_to_string(fixtures().join(name)).unwrap();
    let circuit = Circuit::from_json(&text).unwrap_or_else(|error| panic!("{name}: {error}"));
    (text, circuit)
}

#[test]
fn the_reference_circuits_are_valid_and_written_the_one_way() {
    // (file, components, of which transistors or tubes)
    let references = [
        ("booster.json", 8, 1),
        ("overdrive.json", 36, 2),
        ("tube-amp.json", 76, 8),
        ("power-amp.json", 173, 55),
    ];
    for (name, components, active) in references {
        let (text, circuit) = read(name);
        let problems: Vec<String> = circuit.problems().iter().map(ToString::to_string).collect();
        assert_eq!(problems, [] as [&str; 0], "{name}");
        assert_eq!(circuit.components.len(), components, "{name}");
        let devices = circuit
            .components
            .iter()
            .filter(|c| matches!(c.kind.as_str(), "npn" | "pnp" | "triode" | "pentode"))
            .count();
        assert_eq!(devices, active, "{name}");
        // The file is already what the writer writes, and reads back the same.
        assert_eq!(
            circuit.to_json(),
            text,
            "{name} is not in the canonical form"
        );
        assert_eq!(
            Circuit::from_json(&circuit.to_json()).unwrap(),
            circuit,
            "{name}"
        );
        // Every component is in a stage, and every stage is used.
        for stage in &circuit.stages {
            assert!(
                circuit
                    .components
                    .iter()
                    .any(|c| c.stage.as_ref() == Some(&stage.id)),
                "{name}: nothing is in the stage {}",
                stage.id
            );
        }
    }
}

#[test]
fn the_reference_circuits_have_their_controls_ports_and_probes() {
    let (_, overdrive) = read("overdrive.json");
    let knobs: Vec<&str> = overdrive.controls.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(knobs, ["Drive", "Tone", "Level"]);
    let ports: Vec<(&str, &str)> = overdrive
        .ports
        .iter()
        .map(|port| (port.name.as_str(), port.kind.as_str()))
        .collect();
    assert_eq!(
        ports,
        [("in", "input"), ("out", "output"), ("9V", "supply")]
    );

    let (_, tube) = read("tube-amp.json");
    assert_eq!(tube.controls.len(), 6);
    let transformer = tube
        .components
        .iter()
        .find(|c| c.kind == "transformer")
        .unwrap();
    assert_eq!(transformer.value.as_deref(), Some("3.4k:8"));
    assert_eq!(tube.ports[1].load.as_ref().unwrap().kind, "speaker");
    let sections: Vec<&str> = tube
        .components
        .iter()
        .filter(|c| c.kind == "triode")
        .map(|c| c.reference.as_str())
        .collect();
    assert_eq!(sections, ["V1a", "V1b", "V2a", "V2b", "V3a", "V3b"]);

    let (_, power) = read("power-amp.json");
    let supplies: Vec<(&str, Option<&str>)> = power
        .ports
        .iter()
        .filter(|port| port.kind == "supply")
        .map(|port| (port.name.as_str(), port.voltage.as_deref()))
        .collect();
    assert_eq!(supplies, [("V+", Some("80")), ("V-", Some("-80"))]);
    assert!(power.probes.iter().any(|probe| probe.through.is_some()));
}

/// What `daudio circuit check` says about a file, one line per message.
fn said(text: &str) -> Vec<String> {
    match Circuit::from_json(text) {
        Err(error) => vec![error.to_string()],
        Ok(circuit) => circuit.problems().iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn every_broken_file_gives_its_message() {
    let directory = fixtures().join("broken");
    let mut files: Vec<PathBuf> = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    files.sort();
    assert!(files.len() >= 30, "only {} broken files", files.len());
    for file in files {
        let expected = fs::read_to_string(file.with_extension("txt"))
            .unwrap_or_else(|_| panic!("{} has no .txt beside it", file.display()));
        let expected: Vec<&str> = expected.lines().collect();
        assert!(!expected.is_empty(), "{} expects nothing", file.display());
        let got = said(&fs::read_to_string(&file).unwrap());
        assert_eq!(got, expected, "{}", file.display());
    }
}

#[test]
fn the_messages_the_issue_asks_for_name_the_component_and_field() {
    let message = |name: &str| said(&fs::read_to_string(fixtures().join(name)).unwrap()).join("\n");
    assert_eq!(
        message("broken/unknown-kind.json"),
        "R2.kind: \"resistr\" is not a kind of component; did you mean \"resistor\"?"
    );
    assert!(message("broken/pin-left-open.json").starts_with("Q1.pins.e: left open;"));
    assert_eq!(
        message("broken/duplicate-reference.json")
            .lines()
            .next()
            .unwrap(),
        "R1.ref: there are two components called R1"
    );
    assert_eq!(
        message("broken/net-with-one-pin.json"),
        "nets.oo: only C2.2 is on it; a net joins at least two pins"
    );
    assert_eq!(
        message("broken/value-out-of-range.json"),
        "R2.value: 0 is out of range for a resistor (1 mΩ to 100 GΩ)"
    );
}

#[test]
fn an_empty_circuit_is_valid_and_a_null_pin_is_deliberate() {
    let empty = Circuit::empty("fuzz");
    assert_eq!(empty.problems(), []);
    assert_eq!(Circuit::from_json(&empty.to_json()).unwrap(), empty);
    assert_eq!(
        empty.to_json(),
        "{\n  \"format\": 1,\n  \"name\": \"fuzz\",\n  \"stages\": [],\n  \"components\": [],\n  \
         \"nets\": [\n    {\"name\": \"gnd\", \"class\": \"ground\"}\n  ],\n  \"controls\": [],\n  \
         \"ports\": [],\n  \"probes\": []\n}\n"
    );

    // A pot with an unused lug: written as null, and not a mistake.
    let (_, mut booster) = read("booster.json");
    let pot = booster
        .components
        .iter_mut()
        .find(|c| c.reference == "RV1")
        .unwrap();
    pot.pins.insert("3".to_owned(), None);
    let problems: Vec<String> = booster.problems().iter().map(ToString::to_string).collect();
    assert_eq!(problems, [] as [&str; 0]);
    assert!(
        booster
            .to_json()
            .contains("\"pins\": {\"1\": \"gnd\", \"2\": \"out\", \"3\": null}")
    );
}

#[test]
fn the_writer_orders_and_fills_in_what_a_hand_left_out() {
    let text = r#"{"format": 1, "components": [
        {"pins": {"2": "b", "1": "a"}, "value": "10k", "kind": "resistor", "ref": "R10"},
        {"ref": "R2", "kind": "resistor", "value": "1k", "pins": {"1": "b", "2": "gnd"}, "rot": 0, "mirror": false},
        {"ref": "C1", "kind": "capacitor", "value": "1u", "pins": {"1": "a", "2": "gnd"}, "at": [3, -2], "rot": 90, "mirror": true}
    ], "nets": [{"name": "gnd", "class": "ground"}]}"#;
    let circuit = Circuit::from_json(text).unwrap();
    assert_eq!(circuit.problems(), []);
    let written = circuit.to_json();
    let lines: Vec<&str> = written.lines().map(str::trim).collect();
    assert_eq!(
        lines[5..8],
        [
            r#"{"ref": "C1", "kind": "capacitor", "value": "1u", "pins": {"1": "a", "2": "gnd"}, "at": [3, -2], "rot": 90, "mirror": true},"#,
            r#"{"ref": "R2", "kind": "resistor", "value": "1k", "pins": {"1": "b", "2": "gnd"}},"#,
            r#"{"ref": "R10", "kind": "resistor", "value": "10k", "pins": {"1": "a", "2": "b"}}"#,
        ]
    );
    // Nets that were only used are now listed, with their class.
    assert!(written.contains(r#"{"name": "a", "class": "signal"},"#));
    assert!(written.contains(r#"{"name": "gnd", "class": "ground"}"#));
    // Writing what was read from that is the same again.
    assert_eq!(Circuit::from_json(&written).unwrap().to_json(), written);
}

#[test]
fn the_schema_lists_what_the_code_knows() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/circuit.schema.json");
    let schema: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let strings = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    };
    let defs = &schema["$defs"];
    assert_eq!(schema["properties"]["format"]["const"], FORMAT);
    let known: Vec<&str> = kinds().map(|kind| kind.name).collect();
    assert_eq!(
        strings(&defs["component"]["properties"]["kind"]["enum"]),
        known
    );
    assert_eq!(
        strings(&defs["net"]["properties"]["class"]["enum"]),
        NET_CLASSES
    );
    assert_eq!(
        strings(&defs["port"]["properties"]["kind"]["enum"]),
        PORT_KINDS
    );
    let terminations: Vec<&str> = SOURCE_KINDS.iter().chain(&LOAD_KINDS).copied().collect();
    assert_eq!(
        strings(&defs["termination"]["properties"]["kind"]["enum"]),
        terminations
    );

    // Every key the writer writes is a property in the schema, at each level.
    let (text, _) = read("tube-amp.json");
    let file: Value = serde_json::from_str(&text).unwrap();
    for (key, items) in file.as_object().unwrap() {
        let property = &schema["properties"][key];
        assert!(property.is_object(), "the schema has no `{key}`");
        let Some(reference) = property["items"]["$ref"].as_str() else {
            continue;
        };
        let def = &defs[reference.trim_start_matches("#/$defs/")];
        for item in items.as_array().unwrap() {
            for field in item.as_object().unwrap().keys() {
                assert!(
                    def["properties"][field].is_object(),
                    "the schema's {key} have no `{field}`"
                );
            }
        }
    }
}
