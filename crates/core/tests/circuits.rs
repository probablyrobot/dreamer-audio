//! The circuit files in `fixtures/circuits/`: the reference circuits are
//! valid and written the one way; every broken file says what is wrong
//! with it; and the schema agrees with the code.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::circuit::{
    Arrangement, Circuit, FORMAT, LOAD_KINDS, NET_CLASSES, PORT_KINDS, SOURCE_KINDS, kinds,
};
use serde_json::Value;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/circuits")
}

fn text(name: &str) -> String {
    fs::read_to_string(fixtures().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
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

/// An input may state the largest its source gives. It is one optional
/// field: a file without it is as it was, the operation that adds a
/// port takes it, it is written after what else a port states, and the
/// schema has it.
#[test]
fn an_input_states_the_largest_its_source_gives() {
    let (text, booster) = read("booster.json");
    assert!(!text.contains("\"level\""));
    assert!(booster.ports.iter().all(|port| port.level.is_none()));
    let ops: Vec<daudio_core::circuit::CircuitOp> = serde_json::from_str(
        r#"[
            {"op": "remove_port", "name": "in"},
            {"op": "add_port", "name": "in", "kind": "input", "net": "in",
             "source": {"kind": "line", "resistance": "600"}, "level": "2", "at": [6, 20]}
        ]"#,
    )
    .unwrap();
    let (stated, _) = booster.changed_by(&ops).unwrap();
    assert_eq!(stated.problems(), []);
    let written = stated.to_json();
    assert!(
        written.contains(
            r#"{"name": "in", "kind": "input", "net": "in", "source": {"kind": "line", "resistance": "600"}, "level": "2", "at": [6, 20]}"#
        ),
        "{written}"
    );
    assert_eq!(Circuit::from_json(&written).unwrap(), stated);
    assert!(
        stated
            .summary()
            .contains("  in input on in, source line R=600, at most 2 V peak\n"),
        "{}",
        stated.summary()
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/circuit.schema.json");
    let schema: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    assert!(schema["$defs"]["port"]["properties"]["level"].is_object());
    // It is a voltage, read as any value is.
    let mut unreadable = stated.clone();
    unreadable
        .ports
        .iter_mut()
        .find(|port| port.name == "in")
        .unwrap()
        .level = Some("loud".to_owned());
    let problems: Vec<String> = unreadable
        .problems()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("ports.in.level: "), "{problems:?}");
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

/// The stored pictures of the fixtures: what `Scene::to_svg` gives for
/// each. Run with `DAUDIO_UPDATE_PICTURES=1` to store them again after a
/// change to the drawing, and look at what changed before committing.
#[test]
fn the_pictures_of_the_fixtures_are_the_stored_ones() {
    use daudio_core::scene::Scene;
    let update = std::env::var_os("DAUDIO_UPDATE_PICTURES").is_some();
    the_references_are_laid_out_by_tidy_alone(update);
    for name in ["booster", "overdrive", "tube-amp", "power-amp"] {
        let (_, circuit) = read(&format!("{name}.json"));
        // The single sheet's picture beside the staged one's: the same
        // pieces but the frames, in other places.
        let single = Scene::of(&circuit.arranged(Arrangement::Single));
        let file = fixtures()
            .join("pictures")
            .join(format!("{name}-single.svg"));
        if update {
            fs::write(&file, single.to_svg()).unwrap();
        }
        assert!(
            fs::read_to_string(&file).is_ok_and(|stored| stored == single.to_svg()),
            "{name}: the single sheet differs from {}; run with DAUDIO_UPDATE_PICTURES=1",
            file.display()
        );
        let scene = Scene::of(&circuit);
        // A probe is placed by hand, in each arrangement for itself.
        let keys = |scene: &Scene| {
            scene
                .items
                .iter()
                .map(|item| item.key.clone())
                .filter(|key| !key.starts_with("stage:") && !key.starts_with("probe:"))
                .collect::<BTreeSet<_>>()
        };
        assert_eq!(keys(&single), keys(&scene), "{name}");
        assert!(
            !single
                .items
                .iter()
                .any(|item| item.key.starts_with("stage:"))
        );
        let picture = scene.to_svg();
        let file = fixtures().join("pictures").join(format!("{name}.svg"));
        if update {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, &picture).unwrap();
        }
        let stored = fs::read_to_string(&file).unwrap_or_else(|_| {
            panic!(
                "{} is not stored; run with DAUDIO_UPDATE_PICTURES=1",
                file.display()
            )
        });
        assert!(
            stored == picture,
            "{name}: the drawing differs from {}",
            file.display()
        );

        // Every component, used net and port is a piece of it, once.
        let mut keys: Vec<&str> = scene.items.iter().map(|item| item.key.as_str()).collect();
        for component in &circuit.components {
            assert!(keys.contains(&format!("component:{}", component.reference).as_str()));
        }
        for net in circuit.used_nets() {
            assert!(
                keys.contains(&format!("net:{net}").as_str()),
                "{name}: net {net}"
            );
        }
        for port in &circuit.ports {
            assert!(keys.contains(&format!("port:{}", port.name).as_str()));
        }
        let count = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), count, "{name}: a key twice");
        let [l, t, r, b] = scene.bounds;
        for item in &scene.items {
            let [il, it, ir, ib] = item.bounds;
            assert!(
                il >= l && it >= t && ir <= r && ib <= b,
                "{name}: {} is outside",
                item.key
            );
        }
    }
}

#[test]
fn the_booster_is_drawn_as_placed_with_dots_where_wires_meet() {
    use daudio_core::scene::Scene;
    let (_, booster) = read("booster.json");
    let scene = Scene::of(&booster);
    let svg = |key: &str| {
        scene
            .item(key)
            .unwrap_or_else(|| panic!("no {key}"))
            .svg
            .as_str()
    };
    // Placed, turned and mirrored as the file says.
    assert!(svg("component:Q1").contains("transform=\"translate(20 20)\""));
    assert!(svg("component:R2").contains("transform=\"translate(21 12) rotate(-270)\""));
    assert!(
        svg("component:RV1").contains("transform=\"translate(34 20) rotate(-270) scale(-1 1)\"")
    );
    assert!(!svg("component:Q1").contains("unplaced"));
    // The base node: the capacitor, the bias resistor and the base meet.
    assert_eq!(svg("net:b").matches("<circle").count(), 1);
    assert!(svg("net:b").contains("cx=\"15\" cy=\"20\""));
    // A wire that only turns a corner has no dot.
    assert_eq!(svg("net:sw").matches("<circle").count(), 0);
    // Every pin is reached, so no pin needs a stub and a name.
    assert!(
        scene
            .items
            .iter()
            .all(|item| !item.svg.contains("class=\"stub\""))
    );
    // Two ground symbols, where the file flags them.
    assert_eq!(svg("net:gnd").matches("class=\"sym\"").count(), 2);
    assert!(svg("stage:gain").contains(">Gain stage<"));
    assert!(svg("port:9V").contains(">9V<"));
    assert!(scene.item("probe:out").is_some() && scene.item("probe:ic").is_none());

    // An unplaced circuit: every pin says its net, and names are escaped.
    let (_, mut overdrive) = read("overdrive.json");
    overdrive.stages[0].name = "In <&> out".to_owned();
    for component in &mut overdrive.components {
        component.at = None;
    }
    for net in &mut overdrive.nets {
        net.wires.clear();
    }
    let scene = Scene::of(&overdrive);
    assert!(
        scene
            .item("stage:input")
            .unwrap()
            .svg
            .contains(">In &lt;&amp;&gt; out<")
    );
    assert!(
        scene
            .item("component:R1")
            .unwrap()
            .svg
            .contains("component unplaced")
    );
    assert!(
        scene
            .item("net:vref")
            .unwrap()
            .svg
            .contains("class=\"stub\"")
    );
}

#[test]
fn the_booster_is_built_from_nothing_by_operations_alone() {
    use daudio_core::circuit::CircuitOp;
    let ops: Vec<CircuitOp> = serde_json::from_str(&text("built/booster.ops.json")).unwrap();
    let (built, done) = Circuit::empty("booster").changed_by(&ops).unwrap();
    assert_eq!(done.len(), ops.len());
    assert_eq!(built.to_json(), text("booster.json"));
    assert_eq!(done[2], "added the stage Volume");
    assert_eq!(done[3], "added C1 (capacitor 100n)");
    assert!(built.problems().is_empty());
    // An operation written out is read back the same.
    let again: Vec<CircuitOp> =
        serde_json::from_str(&serde_json::to_string(&ops).unwrap()).unwrap();
    assert_eq!(again, ops);
}

#[test]
fn operations_are_refused_with_a_sentence_and_change_nothing() {
    use daudio_core::circuit::CircuitOp;
    let (_, booster) = read("booster.json");
    let refused = |ops: &str| -> String {
        let ops: Vec<CircuitOp> = serde_json::from_str(ops).unwrap();
        booster.changed_by(&ops).unwrap_err().to_string()
    };
    for (ops, message) in [
        (
            r#"[{"op":"add","ref":"R1","kind":"resistor"}]"#,
            "there is already a component R1; nothing was changed",
        ),
        (
            r#"[{"op":"add","ref":"r9","kind":"resistor"}]"#,
            "\"r9\" is not a reference; write capital letters, a number and for a section a small letter: R1, RV2, V1a; nothing was changed",
        ),
        (
            r#"[{"op":"add","ref":"R9","kind":"resistr"}]"#,
            "\"resistr\" is not a kind of component; did you mean resistor?; nothing was changed",
        ),
        (
            r#"[{"op":"add","ref":"R9","kind":"resistor","pins":{"3":"x"}}]"#,
            "a resistor has no pin \"3\"; its pins are 1, 2; nothing was changed",
        ),
        (
            r#"[{"op":"connect","ref":"Q1","pin":"d","net":"x"}]"#,
            "an NPN transistor has no pin \"d\"; its pins are c, b, e; nothing was changed",
        ),
        (
            r#"[{"op":"connect","ref":"Q1","pin":"b","net":"a b"}]"#,
            "\"a b\" is not a name for a net; use letters, digits and _ - + .; nothing was changed",
        ),
        (
            r#"[{"op":"remove","ref":"R9"}]"#,
            "there is no component R9; nothing was changed",
        ),
        (
            r#"[{"op":"rename_net","from":"b","to":"c"}]"#,
            "there is already a net \"c\"; say merge to join the two; nothing was changed",
        ),
        (
            r#"[{"op":"control","ref":"RV1","setting":1.5}]"#,
            "1.5 is not a setting for RV1; write a number from 0 to 1; nothing was changed",
        ),
        (
            r#"[{"op":"control","ref":"SW1","setting":"up"}]"#,
            "\"up\" is not a position of SW1; it has off, on; nothing was changed",
        ),
        (
            r#"[{"op":"control","ref":"R1","setting":0.5}]"#,
            "there is no potentiometer, trimmer or switch called R1; nothing was changed",
        ),
        (
            r#"[{"op":"set","ref":"R1","field":"stage","value":"tone"}]"#,
            "there is no stage \"tone\"; nothing was changed",
        ),
        (
            r#"[{"op":"rotate","item":"R1","rot":45}]"#,
            "45 is not a rotation; use 0, 90, 180 or 270; nothing was changed",
        ),
        (
            r#"[{"op":"add_probe","name":"x","net":"b","through":"R1"}]"#,
            "a probe is on a net (with or without a minus net) or through a component, one or the other; nothing was changed",
        ),
        (
            r#"[{"op":"order_stages","ids":["out"]}]"#,
            "name every stage once; the stages are gain, out; nothing was changed",
        ),
        (
            r#"[{"op":"unwire","net":"b","wires":[[0,0,1,0]]}]"#,
            "b has no wire from 0, 0 to 1, 0; nothing was changed",
        ),
        // The second of two fails, so the first is not made either.
        (
            r#"[{"op":"set","ref":"R1","field":"value","value":"1M"},{"op":"remove","ref":"R9"}]"#,
            "change 2 of 2 (remove): there is no component R9; nothing was changed",
        ),
    ] {
        assert_eq!(refused(ops), message);
    }
    // An operation with a field it does not have is not an operation.
    assert!(
        serde_json::from_str::<CircuitOp>(r#"{"op":"remove","ref":"R1","really":true}"#).is_err()
    );
}

#[test]
fn operations_keep_the_rest_of_the_circuit_in_step() {
    use daudio_core::circuit::CircuitOp;
    let (_, booster) = read("booster.json");
    let after = |ops: &str| {
        let ops: Vec<CircuitOp> = serde_json::from_str(ops).unwrap();
        booster.changed_by(&ops).unwrap()
    };
    // Removing the pot takes its control; removing R2, the probe through it.
    let (circuit, done) = after(r#"[{"op":"remove","ref":"RV1"},{"op":"remove","ref":"R2"}]"#);
    assert_eq!(
        done,
        [
            "removed RV1, and its control",
            "removed R2, and the probe ic"
        ]
    );
    assert!(
        circuit
            .controls
            .iter()
            .all(|control| control.reference != "RV1")
    );
    assert_eq!(circuit.probes.len(), 1);

    // A net nothing is on any more has no line; one still drawn keeps it.
    let (circuit, _) = after(
        r#"[{"op":"remove","ref":"SW1"},{"op":"remove","ref":"C3"},{"op":"unwire","net":"sw","wires":[[39,14,41,14]]}]"#,
    );
    assert!(circuit.nets.iter().all(|net| net.name != "sw"));

    // Renaming a net reaches pins, ports, probes and the drawing.
    let (circuit, done) = after(r#"[{"op":"rename_net","from":"out","to":"output"}]"#);
    assert_eq!(done, ["renamed the net out to output"]);
    assert_eq!(circuit.ports[1].net, "output");
    assert_eq!(circuit.probes[0].net.as_deref(), Some("output"));
    assert_eq!(
        circuit
            .nets
            .iter()
            .find(|net| net.name == "output")
            .unwrap()
            .wires
            .len(),
        2
    );
    assert!(circuit.problems().is_empty());

    // Joining two nets keeps the wires of both.
    let (circuit, done) = after(r#"[{"op":"rename_net","from":"sw","to":"o","merge":true}]"#);
    assert_eq!(done, ["joined sw into o"]);
    assert_eq!(
        circuit
            .nets
            .iter()
            .find(|net| net.name == "o")
            .unwrap()
            .wires
            .len(),
        4
    );

    // A transistor becomes a JFET: the pins are told where to go.
    let (circuit, done) = after(
        r#"[{"op":"replace","ref":"Q1","kind":"jfet_n","model":"J201","pins":{"c":"d","b":"g","e":"s"}}]"#,
    );
    assert_eq!(done, ["Q1 is now an N-channel JFET"]);
    let q1 = circuit
        .components
        .iter()
        .find(|c| c.reference == "Q1")
        .unwrap();
    assert_eq!(q1.pins["d"].as_deref(), Some("c"));
    assert_eq!(q1.pins["s"].as_deref(), Some("gnd"));
    assert_eq!((q1.at, q1.part.as_deref()), (Some([20, 20]), None));
    // Without being told, what does not fit is left off and said.
    let (_, done) = after(r#"[{"op":"replace","ref":"Q1","kind":"jfet_n","model":"J201"}]"#);
    assert_eq!(
        done,
        ["Q1 is now an N-channel JFET; what was on pin b and c and e is no longer connected to it"]
    );

    // A new pot gets a control when it is first set.
    let (circuit, done) = after(
        r#"[{"op":"add","ref":"RV2","kind":"potentiometer","value":"10k lin"},{"op":"control","ref":"RV2","name":"Tone"},{"op":"control","ref":"RV2","setting":0.25}]"#,
    );
    assert_eq!(done[1..], ["RV2 (Tone) is at 0.5", "RV2 (Tone) is at 0.25"]);
    assert_eq!(circuit.controls.len(), 3);
    // A value that makes no sense is not refused: the checks say so after.
    let (circuit, _) = after(r#"[{"op":"set","ref":"R1","field":"value","value":"big"}]"#);
    assert!(
        circuit
            .problems()
            .iter()
            .any(|problem| problem.at == "R1.value")
    );
}

#[test]
fn the_summary_is_the_circuit_in_a_few_lines() {
    let (_, booster) = read("booster.json");
    if std::env::var_os("DAUDIO_UPDATE_PICTURES").is_some() {
        fs::write(
            fixtures().join("built/booster.summary.txt"),
            booster.summary(),
        )
        .unwrap();
    }
    assert_eq!(booster.summary(), text("built/booster.summary.txt"));
    assert_eq!(
        booster.detail("Q1").unwrap(),
        "Q1 is an NPN transistor\n  model: QN_SMALL\n  part: 2N5088\n  stage: gain (Gain stage)\n  at: 20, 20\n  \
         pin c: c, with C2.1 R1.2 R2.2\n  pin b: b, with C1.2 R1.1\n  pin e: gnd, with RV1.1\n"
    );
    assert_eq!(
        booster.detail("vcc").unwrap(),
        "vcc is a supply net\n  on it: R2.1 port 9V\n  wires: 21,6,21,9\n"
    );
    assert!(
        booster
            .detail("RV1")
            .unwrap()
            .contains("  control: Volume at 0.7\n")
    );
    assert!(
        booster
            .detail("R2")
            .unwrap()
            .contains("  probe: ic measures the current through it\n")
    );
    assert_eq!(booster.detail("Q9"), None);
    // The large one stays one line a part.
    let (_, amp) = read("power-amp.json");
    let summary = amp.summary();
    let parts = amp.components.len() + amp.used_nets().len() + amp.controls.len();
    let rest = amp.ports.len() + amp.probes.len() + 2 * amp.stages.len() + 12;
    assert!(
        summary.lines().count() <= parts + rest,
        "{}",
        summary.lines().count()
    );
    assert!(summary.contains("\n  Q55 pnp "));
}

/// `schema/circuit-op.schema.json` describes the operations there are:
/// every one, by the name it is read by, with the fields it must have.
#[test]
fn the_schema_of_operations_names_every_operation() {
    use daudio_core::circuit::{CircuitOp, OP_NAMES};
    let schema =
        fs::read_to_string(fixtures().join("../../schema/circuit-op.schema.json")).unwrap();
    let schema: serde_json::Value = serde_json::from_str(&schema).unwrap();
    let described: Vec<&str> = schema["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|op| op["properties"]["op"]["const"].as_str().unwrap())
        .collect();
    assert_eq!(described, OP_NAMES);
    for op in schema["oneOf"].as_array().unwrap() {
        let name = op["properties"]["op"]["const"].as_str().unwrap();
        // With nothing but its name, an operation is missing exactly the
        // first field the schema requires, or is complete.
        let bare = serde_json::from_value::<CircuitOp>(serde_json::json!({ "op": name }));
        let required: Vec<&str> = op["required"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f.as_str())
            .collect();
        match bare {
            Ok(read) => {
                assert_eq!(required, ["op"], "{name}");
                assert_eq!(read.name(), name);
            }
            Err(error) => {
                let message = error.to_string();
                assert!(
                    message.contains(&format!("missing field `{}`", required[1])),
                    "{name}: {message}"
                );
            }
        }
        // And it has no field the schema does not list.
        let fields = op["properties"].as_object().unwrap();
        for field in [
            "ref", "name", "net", "item", "id", "from", "ids", "kind", "pin", "field", "to",
            "class", "at", "rot", "mirror", "wires",
        ] {
            if fields.contains_key(field) {
                continue;
            }
            let extra = serde_json::json!({ "op": name, field: "x" });
            let message = serde_json::from_value::<CircuitOp>(extra)
                .unwrap_err()
                .to_string();
            assert!(
                message.contains("unknown field") || message.contains("missing field"),
                "{name}.{field}: {message}"
            );
        }
    }
    // The booster's operations are all of described kinds.
    let ops: Vec<CircuitOp> = serde_json::from_str(&text("built/booster.ops.json")).unwrap();
    assert!(ops.iter().all(|op| OP_NAMES.contains(&op.name())));
}

/// The three large references are placed and wired by `tidy` and nothing
/// else: with every place and wire taken away, `tidy` gives the file
/// again, and `tidy` of the single sheet its single sheet. All four
/// read well in both arrangements, and on the single sheet no net
/// between two stages is left to its name but those the answer names
/// with the reason. (Called from the pictures test, so that storing the
/// files again and storing their pictures do not race.)
fn the_references_are_laid_out_by_tidy_alone(update: bool) {
    use daudio_core::circuit::CircuitOp;
    use daudio_core::layout::lint;
    let single = CircuitOp::Tidy {
        stage: None,
        sheet: Some("single".to_owned()),
    };
    for name in ["booster", "overdrive", "tube-amp", "power-amp"] {
        let (stored, mut bare) = read(&format!("{name}.json"));
        bare.single = None;
        // The booster is laid out by hand, by stage; its single sheet
        // is tidy's like the others'.
        if name == "booster" {
            let (tidy, said) = bare.changed_by(std::slice::from_ref(&single)).unwrap();
            if update {
                fs::write(fixtures().join(format!("{name}.json")), tidy.to_json()).unwrap();
            } else {
                assert!(
                    tidy.to_json() == stored,
                    "{name}.json is not what tidy gives; store it again"
                );
            }
            joined_by_wires(name, &tidy, &said[0]);
            continue;
        }
        for component in &mut bare.components {
            (component.at, component.rot, component.mirror) = (None, 0, false);
        }
        for net in &mut bare.nets {
            net.wires.clear();
            net.flags.clear();
        }
        for port in &mut bare.ports {
            (port.at, port.rot) = (None, 0);
        }
        for probe in &mut bare.probes {
            probe.at = None;
        }
        assert!(lint(&bare).iter().any(|finding| finding.rule == "unplaced"));
        let (tidy, said) = bare
            .changed_by(&[
                CircuitOp::Tidy {
                    stage: None,
                    sheet: None,
                },
                single.clone(),
            ])
            .unwrap();
        assert!(
            said[0].starts_with(&format!(
                "laid out {} components in ",
                bare.components.len()
            )),
            "{}",
            said[0]
        );
        assert!(
            said[1].starts_with(&format!(
                "laid out {} components on one sheet, ",
                bare.components.len()
            )) && said[1].ends_with(", on the single sheet"),
            "{}",
            said[1]
        );
        joined_by_wires(name, &tidy, &said[1]);
        if update {
            fs::write(fixtures().join(format!("{name}.json")), tidy.to_json()).unwrap();
        } else {
            assert!(
                tidy.to_json() == stored,
                "{name}.json is not what tidy gives; store it again"
            );
        }
        // Nothing of the circuit itself changed.
        assert!(tidy.problems().is_empty());
        assert_eq!(tidy.used_nets(), bare.used_nets());
    }
    for name in ["booster", "overdrive", "tube-amp", "power-amp"] {
        let (_, circuit) = read(&format!("{name}.json"));
        assert!(circuit.single.is_some(), "{name} keeps a single sheet");
        for arrangement in [Arrangement::Staged, Arrangement::Single] {
            let findings: Vec<String> = lint(&circuit.arranged(arrangement))
                .iter()
                .map(ToString::to_string)
                .collect();
            assert_eq!(findings, Vec::<String>::new(), "{name} {arrangement:?}");
        }
    }
}

/// On the single sheet every signal net that joins two stages is drawn
/// as wires, but those the answer of `tidy` names with their reason.
fn joined_by_wires(name: &str, circuit: &Circuit, said: &str) {
    let single = circuit.arranged(Arrangement::Single);
    let named = said
        .split_once("; named at their pins: ")
        .map_or("", |(_, named)| named);
    let named: BTreeSet<&str> = named
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .collect();
    let mut between = 0;
    for net in single.nets.iter().filter(|net| net.class == "signal") {
        let stages: BTreeSet<&str> = single
            .components
            .iter()
            .filter(|component| component.pins.values().flatten().any(|on| *on == net.name))
            .filter_map(|component| component.stage.as_deref())
            .collect();
        if stages.len() < 2 {
            continue;
        }
        between += 1;
        assert!(
            !net.wires.is_empty() || named.contains(net.name.as_str()),
            "{name}: the net {} joins {stages:?} and is neither drawn nor named in: {said}",
            net.name
        );
    }
    assert!(between > 0, "{name} has nets between its stages");
    // And most of them are wires: the sheet is joined, not named.
    let drawn = single
        .nets
        .iter()
        .filter(|net| net.class == "signal" && !net.wires.is_empty())
        .count();
    assert!(drawn * 2 > single.nets.len() / 2, "{name}: {drawn} drawn");
}

#[test]
fn the_linter_says_what_reads_badly_and_what_to_do() {
    use daudio_core::circuit::CircuitOp;
    use daudio_core::layout::lint;
    let (_, booster) = read("booster.json");
    let found = |ops: &str| -> Vec<String> {
        let ops: Vec<CircuitOp> = serde_json::from_str(ops).unwrap();
        let (changed, _) = booster.changed_by(&ops).unwrap();
        lint(&changed)
            .iter()
            .map(|finding| format!("{} {finding}", finding.rule))
            .collect()
    };
    let has = |ops: &str, wanted: &str| {
        let found = found(ops);
        assert!(
            found.iter().any(|line| line.starts_with(wanted)),
            "no `{wanted}` in {found:#?}"
        );
    };
    has(
        r#"[{"op":"move","item":"R2","at":[16,14]}]"#,
        "overlap R1: R1 is drawn over R2; move one of them",
    );
    has(
        r#"[{"op":"move","item":"R2","at":[18,14]}]"#,
        "label R1: the text \"R1\" of R1 is over R2; move one apart",
    );
    has(
        r#"[{"op":"wire","net":"in","wires":[[9,20,9,26],[9,26,20,26],[20,26,20,19]]}]"#,
        "through nets.in: the wire from 20, 26 to 20, 19 goes through Q1; take it around",
    );
    has(
        r#"[{"op":"wire","net":"sw","wires":[[41,14,44,17]]}]"#,
        "diagonal nets.sw: the wire from 41, 14 to 44, 17 is diagonal; draw it as a horizontal and a vertical piece",
    );
    has(
        r#"[{"op":"wire","net":"sw","wires":[[41,14,44,14]]}]"#,
        "loose nets.sw: a wire ends at 44, 14 on nothing; take it to a pin of the net or remove it",
    );
    has(
        r#"[{"op":"wire","net":"sw","wires":[[39,14,39,17],[39,17,31,17]]}]"#,
        "along nets.o: the wire from 29, 17 to 34, 17 runs along a wire of the net sw; they look joined. Move one aside",
    );
    has(
        r#"[{"op":"flag","net":"gnd","at":[21,22],"rot":180}]"#,
        "upside-down nets.gnd: at 21, 22 the ground symbol points up; turn it to 0",
    );
    has(
        r#"[{"op":"move","item":"R1"},{"op":"move","item":"port:in"}]"#,
        "unplaced R1: R1 has no place; place it, or tidy the stage",
    );
    has(
        r#"[{"op":"move","item":"port:in"}]"#,
        "unplaced ports.in: it has no place; move it to where its net begins or ends",
    );
    // Two crossings are allowed in a circuit this small; this makes three.
    has(
        r#"[{"op":"wire","net":"in","wires":[[14,18,16,18],[31,15,31,19],[38,18,38,22]]}]"#,
        "crossings nets: wires cross in ",
    );

    // Placing by relation: beside, in line with the pin they share, and
    // turned so that a pin faces a way.
    let ops: Vec<CircuitOp> = serde_json::from_str(
        r#"[{"op":"add","ref":"R3","kind":"resistor","value":"1k","pins":{"1":"o","2":"x"}},
            {"op":"place","ref":"R3","relation":"right_of","of":"C2"},
            {"op":"add","ref":"Q2","kind":"npn","model":"QN_SMALL","pins":{"c":"x","b":"y","e":"gnd"}},
            {"op":"place","ref":"Q2","relation":"below","of":"R3","pin":"c","faces":"up"}]"#,
    )
    .unwrap();
    let (placed, said) = booster.changed_by(&ops).unwrap();
    let at = |reference: &str| {
        placed
            .components
            .iter()
            .find(|c| c.reference == reference)
            .unwrap()
            .at
            .unwrap()
    };
    assert_eq!(
        said[1],
        format!("R3 is right of C2, at {}, {}", at("R3")[0], at("R3")[1])
    );
    // In line with C2's pin on the net they share, and clear of it.
    assert_eq!(at("R3")[1], 17);
    assert!(at("R3")[0] > 29 + 3);
    assert!(at("Q2")[1] > at("R3")[1]);
    // Clear of the part it was put beside; what else is there is the
    // linter's to say, and the caller's to move.
    let against = |one: &str, other: &str| {
        lint(&placed).iter().any(|finding| {
            let text = finding.to_string();
            text.contains(one) && text.contains(other)
        })
    };
    assert!(!against("R3", "C2") && !against("Q2", "R3"));
    for (op, message) in [
        (
            r#"{"op":"place","ref":"R1","relation":"beside","of":"R2"}"#,
            "\"beside\" is not a relation; use right_of, left_of, above or below; nothing was changed",
        ),
        (
            r#"{"op":"place","ref":"R1","relation":"below","of":"R1"}"#,
            "R1 cannot be placed beside itself; nothing was changed",
        ),
        (
            r#"{"op":"place","ref":"R1","relation":"below","of":"R2","pin":"1"}"#,
            "give both `pin` and `faces`, or neither; nothing was changed",
        ),
        (
            r#"{"op":"tidy","stage":"tone"}"#,
            "there is no stage \"tone\"; nothing was changed",
        ),
    ] {
        let op: CircuitOp = serde_json::from_str(op).unwrap();
        assert_eq!(booster.changed_by(&[op]).unwrap_err().to_string(), message);
    }
    // One stage laid out where it is: the other stage does not move.
    let (one, said) = booster
        .changed_by(&[CircuitOp::Tidy {
            stage: Some("out".to_owned()),
            sheet: None,
        }])
        .unwrap();
    assert!(
        said[0].starts_with("laid out 3 components in 1 stage; "),
        "{}",
        said[0]
    );
    let place = |circuit: &Circuit, reference: &str| {
        circuit
            .components
            .iter()
            .find(|c| c.reference == reference)
            .unwrap()
            .at
    };
    assert_eq!(place(&one, "Q1"), place(&booster, "Q1"));
    assert_ne!(place(&one, "RV1"), place(&booster, "RV1"));
}

#[test]
fn a_picture_is_the_drawing_with_its_colours_written_out() {
    use daudio_core::scene::{DARK, PAPER, Scene, Sheet, TitleBlock, picture};
    let (_, booster) = read("booster.json");
    let scene = Scene::of(&booster);
    let plain = Sheet {
        stage: None,
        palette: PAPER,
        title: None,
    };
    let whole = picture(&booster, &plain).unwrap();
    // Every piece of the canvas, as it is, in the same order.
    let mut from = 0;
    for item in &scene.items {
        let at = whole.svg[from..].find(&format!("{}\n", item.svg));
        from += at.unwrap_or_else(|| panic!("{} is not in the picture, or out of order", item.key));
    }
    // Nothing a plain reader of SVG cannot do.
    assert!(!whole.svg.contains("var(") && !whole.svg.contains("transparent"));
    assert!(whole.svg.contains("fill=\"#ffffff\"") && whole.svg.contains("color:#16181b"));
    let [l, t, r, b] = scene.bounds;
    assert_eq!(whole.size, [r - l, b - t]);
    assert!(!whole.svg.contains("class=\"sheet\""));

    let block = TitleBlock {
        title: "Boost <1> & more".to_owned(),
        lines: vec![
            ("project".to_owned(), "pedals/booster".to_owned()),
            ("revision".to_owned(), "1a2b3c4".to_owned()),
        ],
    };
    let titled = picture(
        &booster,
        &Sheet {
            palette: DARK,
            title: Some(&block),
            ..plain
        },
    )
    .unwrap();
    for wanted in [
        ">Boost &lt;1&gt; &amp; more</text>",
        ">project</text>",
        ">pedals/booster</text>",
        ">1a2b3c4</text>",
        // The sheet, a supply net and the first probe, each in the
        // palette's colour, written out.
        &format!("fill=\"{}\"", DARK.paper),
        &format!(".scene .net.supply{{color:{}}}", DARK.supply),
        &format!(".scene .probe{{color:{}}}", DARK.probes[0]),
        "class=\"probe p0\"",
    ] {
        assert!(titled.svg.contains(wanted), "{wanted}");
    }
    // Nothing is left for a reader of the file to look up.
    assert!(!titled.svg.contains("var(--"));
    // The block is under the drawing, not over it.
    assert_eq!(titled.size[0], whole.size[0]);
    assert!(titled.size[1] > whole.size[1] + 5.0);

    // One stage, by id or by name: its own parts, in a smaller view.
    let stage = |name| {
        picture(
            &booster,
            &Sheet {
                stage: Some(name),
                ..plain
            },
        )
    };
    let out = stage("Volume").unwrap();
    assert_eq!(stage("out").unwrap(), out);
    assert!(out.size[0] < whole.size[0]);
    for (piece, there) in [
        ("stage:out", true),
        ("component:RV1", true),
        ("net:out", true),
        ("stage:gain", false),
        ("component:Q1", false),
    ] {
        assert_eq!(
            out.svg.contains(&format!("data-key=\"{piece}\"")),
            there,
            "{piece}"
        );
    }
    assert_eq!(stage("tone").unwrap_err(), "there is no stage `tone`");
}

/// The netlist of a fixture, from the models that come with the app.
fn netlist_of(circuit: &Circuit) -> Result<daudio_core::netlist::Netlist, Vec<String>> {
    use daudio_core::models::Library;
    use daudio_core::netlist::{Options, netlist};
    netlist(circuit, Library::generic(), Options::default())
        .map_err(|problems| problems.iter().map(ToString::to_string).collect())
}

/// A fixture changed by operations given as JSON.
fn changed(circuit: &Circuit, ops: &str) -> Circuit {
    let ops: Vec<daudio_core::circuit::CircuitOp> = serde_json::from_str(ops).unwrap();
    circuit.changed_by(&ops).unwrap().0
}

#[test]
fn the_netlists_of_the_fixtures_are_the_stored_ones() {
    // `DAUDIO_UPDATE_NETLISTS=1` stores them again after a change to the
    // generator; read the difference before committing it.
    let update = std::env::var_os("DAUDIO_UPDATE_NETLISTS").is_some();
    for name in ["booster", "overdrive", "tube-amp", "power-amp"] {
        let (_, circuit) = read(&format!("{name}.json"));
        let made = netlist_of(&circuit).unwrap();
        // The same circuit, the same text and so the same hash.
        assert_eq!(netlist_of(&circuit).unwrap(), made);
        assert_eq!(made.hash().len(), 32);
        let file = fixtures().join(format!("netlists/{name}.cir"));
        if update {
            fs::write(&file, &made.text).unwrap();
        }
        let stored = fs::read_to_string(&file).unwrap_or_default();
        assert!(
            made.text == stored,
            "{name}.cir is not what the generator gives; store it again"
        );
        // Where a part is drawn is not part of the netlist.
        let mut moved = circuit.clone();
        for component in &mut moved.components {
            component.at = None;
        }
        assert_eq!(netlist_of(&moved).unwrap().hash(), made.hash());
        // Every component is in the map, and every net but the ground.
        for component in &circuit.components {
            assert!(
                made.map.elements.values().any(|origin| {
                    *origin == daudio_core::netlist::Origin::Component(component.reference.clone())
                }),
                "{name}: {}",
                component.reference
            );
        }
        for net in circuit.nets.iter().filter(|net| net.class != "ground") {
            assert!(
                made.map.node_of(&net.name).is_some(),
                "{name}: {}",
                net.name
            );
        }
    }
}

#[test]
fn a_netlist_follows_the_controls_and_names_what_it_made() {
    use daudio_core::netlist::Origin;
    let (_, booster) = read("booster.json");
    let made = netlist_of(&booster).unwrap();
    let has = |made: &daudio_core::netlist::Netlist, line: &str| {
        assert!(
            made.text.lines().any(|l| l == line),
            "no {line:?} in:\n{}",
            made.text
        );
    };
    // The title, then each model once, then the world, then the parts.
    assert!(
        made.text
            .starts_with("* Booster\n* Models\n.model QN_SMALL NPN(")
    );
    assert_eq!(made.text.matches(".model").count(), 1);
    has(&made, "V_9V vcc 0 DC 9e0");
    has(&made, "V_in in_emf 0 DC 0 AC 1");
    has(&made, "R_in in_emf in_coil 6e3");
    has(&made, "L_in in_coil in 2.5e0");
    has(&made, "C_in in 0 5e-10");
    has(&made, "R_out out 0 1e6");
    has(&made, "Q1 c b 0 QN_SMALL");
    // A 100k logarithmic track at 0.7 of its rotation: 25.8 % below the
    // wiper, and an ohm at each end.
    has(&made, "RV1_lo 0 out 2.58435277e4");
    has(&made, "RV1_hi out o 7.41584723e4");
    // The switch is off.
    has(&made, "R_SW1 o sw 1e9");
    // The current through R2 is read in a source of no voltage before it.
    has(&made, "V_sense_ic vcc r2_sense DC 0");
    has(&made, "R2 r2_sense c 1e4");
    assert_eq!(made.map.probes["ic"], "i(v_sense_ic)");
    assert_eq!(made.map.probes["out"], "v(out)");
    assert_eq!(made.map.inputs["in"], "V_in");
    assert_eq!(made.map.outputs["out"], "out");

    // Names lead back, as ngspice writes them.
    let part = |reference: &str| Some(Origin::Component(reference.to_owned()));
    assert_eq!(made.map.origin_of("q1").cloned(), part("Q1"));
    assert_eq!(made.map.origin_of("RV1_LO").cloned(), part("RV1"));
    assert_eq!(
        made.map.origin_of("v(r2_sense)").cloned(),
        Some(Origin::Probe("ic".to_owned()))
    );
    assert_eq!(
        made.map.origin_of("v_in").cloned(),
        Some(Origin::Port("in".to_owned()))
    );
    assert_eq!(made.map.net_of("V(vcc)"), Some("vcc"));
    assert_eq!(made.map.net_of("0"), None);
    assert_eq!(made.map.origin_of("r99"), None);
    let (_, overdrive) = read("overdrive.json");
    let made = netlist_of(&overdrive).unwrap();
    assert_eq!(made.map.origin_of("d.x_u1a.dhi").cloned(), part("U1a"));
    assert_eq!(made.map.origin_of("v(x_u1b.x)").cloned(), part("U1b"));
    has(&made, "X_U1a p1 m1 vcc 0 o1 OPAMP_AUDIO");
    // The op-amp's model and the diode it needs, once each for two sections.
    assert_eq!(made.text.matches(".subckt OPAMP_AUDIO").count(), 1);
    assert_eq!(made.text.matches(".model D_CLAMP").count(), 1);
    // The second section may leave the supply pins to the first.
    let mut shared = overdrive.clone();
    for component in &mut shared.components {
        if component.reference == "U1b" {
            component.pins.insert("v+".to_owned(), None);
            component.pins.insert("v-".to_owned(), None);
        }
    }
    assert_eq!(netlist_of(&shared).unwrap().text, made.text);

    // A setting changes the netlist, and so its hash.
    let on = changed(
        &booster,
        r#"[{"op":"control","ref":"SW1","name":"Bright","setting":"on"}]"#,
    );
    let on = netlist_of(&on).unwrap();
    assert!(on.text.contains("R_SW1 o sw 1e-2\n"));
    assert_ne!(on.hash(), netlist_of(&booster).unwrap().hash());
}

#[test]
fn what_cannot_be_simulated_is_refused_with_the_part_it_is_about() {
    let (_, booster) = read("booster.json");
    let with_model = |model: &str| {
        let mut circuit = booster.clone();
        circuit
            .components
            .iter_mut()
            .find(|c| c.reference == "Q1")
            .unwrap()
            .model = Some(model.to_owned());
        netlist_of(&circuit)
    };
    assert_eq!(
        with_model("2N5088").unwrap_err(),
        [
            "Q1.model: the model 2N5088 of Q1 is not in the model library; QN_SMALL is a generic \
             model of its class, or import the part's own"
        ]
    );
    assert_eq!(
        with_model("D_SIGNAL").unwrap_err(),
        [
            "Q1.model: the model D_SIGNAL is a .model of type D; Q1 is an NPN transistor and needs \
          a .model of type NPN, or a subcircuit with 3 pins"
        ]
    );
    // A subcircuit with as many pins stands in for a device.
    assert!(
        with_model("TRIODE_12AX7")
            .unwrap()
            .text
            .contains("X_Q1 c b 0 TRIODE_12AX7\n")
    );
    // Two capacitors in series: the net between them is held by nothing.
    let series = changed(
        &booster,
        r#"[{"op":"add","ref":"C8","kind":"capacitor","value":"1n","pins":{"1":"o","2":"mid"}},
            {"op":"add","ref":"C9","kind":"capacitor","value":"1n","pins":{"1":"mid","2":"gnd"}}]"#,
    );
    assert_eq!(
        netlist_of(&series).unwrap_err(),
        [
            "nets.mid: the net mid floats: no direct current can reach the ground from there, so \
          the voltage is not defined. On it: C8, C9. Give it a resistor to ground or to a net \
          that has one"
        ]
    );
    // The checks let a circuit wait for its ground; a simulation cannot.
    let mut bare = Circuit::empty("bare");
    bare.nets.clear();
    assert!(bare.problems().is_empty());
    assert_eq!(
        netlist_of(&bare).unwrap_err(),
        [
            "nets: there is no ground net, and every voltage is measured from one; give a net \
          the class ground"
        ]
    );
    // What is wrong with the circuit itself is said as the checks say it.
    let (_, unfinished) = read("broken/model-missing.json");
    let said = netlist_of(&unfinished).unwrap_err();
    assert_eq!(
        said,
        unfinished
            .problems()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    );
    assert!(!said.is_empty());
}

#[test]
fn a_transformer_with_its_inductance_written_is_given_it() {
    let (text, circuit) = read("tube-amp.json");
    let assumed = netlist_of(&circuit).unwrap().text;
    // 3.4k and a corner at 17 Hz: 32 H, a quarter of it in each half.
    assert!(assumed.contains("L_T1_p1 pa t1_p1 8.00483442e0\n"));
    let circuit = Circuit::from_json(&text.replace("\"3.4k:8\"", "\"3.4k:8 40H\"")).unwrap();
    assert!(circuit.problems().is_empty());
    let known = netlist_of(&circuit).unwrap().text;
    assert!(known.contains("L_T1_p1 pa t1_p1 1e1\n"), "{known}");
    // The secondary's follows from the impedances, as before.
    assert!(known.contains("L_T1_s spk t1_s 9.41176471e-2\n"), "{known}");
    let circuit = Circuit::from_json(&text.replace("\"3.4k:8\"", "\"3.4k:8 40\"")).unwrap();
    assert!(
        netlist_of(&circuit)
            .unwrap()
            .text
            .contains("L_T1_p1 pa t1_p1 1e1\n")
    );
    let circuit = Circuit::from_json(&text.replace("\"3.4k:8\"", "\"3.4k:8 40V\"")).unwrap();
    assert!(
        circuit.problems()[0]
            .to_string()
            .contains("\"3.4k:8 40V\" is not a transformer's value"),
        "{:?}",
        circuit.problems()
    );
}

/// A loudspeaker says what it is itself: a woofer of 4 Ω that resonates
/// at 32 Hz is not the guitar loudspeaker a load is taken to be where
/// it says nothing. Its resonance is where it says, as sharp as it
/// says, and its impedance there is the same resistance more.
#[test]
fn a_speaker_that_states_its_resonance_is_made_with_it() {
    use std::f64::consts::TAU;
    let (text, usual) = read("tube-amp.json");
    let stated = text.replace(
        "{\"kind\": \"speaker\", \"resistance\": \"8\"}",
        "{\"kind\": \"speaker\", \"resistance\": \"4\", \"inductance\": \"1.2m\", \
         \"resonance\": \"32Hz\", \"q\": \"3.1\"}",
    );
    assert_ne!(stated, text);
    let circuit = Circuit::from_json(&stated).unwrap();
    assert!(circuit.problems().is_empty(), "{:?}", circuit.problems());
    // Written back as it was read.
    assert!(
        circuit
            .to_json()
            .contains("\"resonance\": \"32Hz\", \"q\": \"3.1\"")
    );
    let made = netlist_of(&circuit).unwrap().text;
    let value = |name: &str| -> f64 {
        made.lines()
            .find(|line| line.split(' ').next() == Some(name))
            .unwrap_or_else(|| panic!("no {name} in\n{made}"))
            .rsplit(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let (ohms, henries, farads) = (
        value("R_spk_cone"),
        value("L_spk_cone"),
        value("C_spk_cone"),
    );
    assert_eq!(value("L_spk_coil"), 1.2e-3);
    // Scaled from 8 Ω: half the coil's resistance and the resonance's.
    assert_eq!((value("R_spk_coil"), ohms), (3.2, 20.0));
    let hertz = 1.0 / (TAU * (henries * farads).sqrt());
    let q = ohms * (farads / henries).sqrt();
    assert!((hertz - 32.0).abs() < 1e-6, "{hertz}");
    assert!((q - 3.1).abs() < 1e-6, "{q}");
    // One that says nothing is the usual, to the digit, as before.
    let made = netlist_of(&usual).unwrap().text;
    assert!(made.contains("L_spk_cone spk_cone 0 1.8e-2\n"), "{made}");
    assert!(made.contains("C_spk_cone spk_cone 0 3.5e-4\n"), "{made}");
    // Only a speaker resonates, and at a frequency.
    for (wrong, says) in [
        (
            "{\"kind\": \"resistive\", \"resistance\": \"8\", \"resonance\": \"32Hz\"}",
            "only a speaker has one",
        ),
        (
            "{\"kind\": \"speaker\", \"resistance\": \"8\", \"q\": \"sharp\"}",
            "is not a resonance's Q",
        ),
        (
            "{\"kind\": \"speaker\", \"resistance\": \"8\", \"resonance\": \"0.2Hz\"}",
            "out of range for a speaker's resonance",
        ),
    ] {
        let circuit = Circuit::from_json(
            &text.replace("{\"kind\": \"speaker\", \"resistance\": \"8\"}", wrong),
        )
        .unwrap();
        let problems: Vec<String> = circuit.problems().iter().map(ToString::to_string).collect();
        assert!(
            problems.iter().any(|problem| problem.contains(says)),
            "{wrong}: {problems:?}"
        );
    }
}

/// A transformer says what it is itself: one that is not the kind the
/// usual figures are of (an interstage transformer, with windings of
/// kilohms and a loose coupling) is made with its own resistances and
/// couplings, and one that states none of them with the usual.
#[test]
fn a_transformer_that_states_its_windings_and_couplings_is_made_with_them() {
    let (text, _) = read("tube-amp.json");
    let own = "10k:600 12H rp=820 rs=45 k=0.998 kh=0.99";
    let circuit = Circuit::from_json(&text.replace("\"3.4k:8\"", &format!("\"{own}\""))).unwrap();
    assert!(circuit.problems().is_empty(), "{:?}", circuit.problems());
    let made = netlist_of(&circuit).unwrap().text;
    let line = |name: &str| {
        made.lines()
            .find(|line| line.split(' ').next() == Some(name))
            .unwrap_or_else(|| panic!("no {name} in\n{made}"))
            .rsplit(' ')
            .next()
            .unwrap()
            .to_owned()
    };
    // Half of each in a half of the primary; the secondary in one piece.
    assert_eq!(line("L_T1_p1"), "3e0");
    assert_eq!(line("R_T1_p1"), "4.1e2");
    assert_eq!(line("R_T1_p2"), "4.1e2");
    assert_eq!(line("R_T1_s"), "4.5e1");
    assert_eq!(line("K_T1_1"), "9.9e-1", "the halves of the primary");
    assert_eq!(line("K_T1_2"), "9.98e-1");
    assert_eq!(line("K_T1_3"), "9.98e-1");
    // A winding said to have no resistance has none, and no node for it.
    let bare = Circuit::from_json(&text.replace("\"3.4k:8\"", "\"3.4k:8 rs=0\"")).unwrap();
    let made_bare = netlist_of(&bare).unwrap().text;
    assert!(!made_bare.contains("R_T1_s "), "{made_bare}");
    assert!(made_bare.contains("R_T1_p1 "), "{made_bare}");
    // What is written twice, or is no share of the flux, is no value.
    for wrong in ["3.4k:8 rp=90 rp=90", "3.4k:8 k=1.5", "3.4k:8 turns=20"] {
        let circuit =
            Circuit::from_json(&text.replace("\"3.4k:8\"", &format!("\"{wrong}\""))).unwrap();
        assert!(
            circuit.problems()[0]
                .to_string()
                .contains("is not a transformer's value"),
            "{wrong}: {:?}",
            circuit.problems()
        );
    }
}

#[test]
fn what_a_run_found_lies_over_the_drawing_where_nothing_else_is() {
    use daudio_core::results::{OperatingPoint, Warning};
    use daudio_core::scene::{self, Scene, ShapeKind};

    let (_, circuit) = read("booster.json");
    let point = OperatingPoint {
        nets: [
            ("b", 0.64),
            ("c", 4.5),
            ("gnd", 0.0),
            ("vcc", 9.0),
            ("gone", 1.0),
        ]
        .into_iter()
        .map(|(net, volts)| (net.to_owned(), volts))
        .collect(),
        ..OperatingPoint::default()
    };
    let warnings = [
        Warning {
            reference: "Q1".to_owned(),
            message: "Q1 is saturated".to_owned(),
        },
        Warning {
            reference: "Q1".to_owned(),
            message: "Q1 is <hot>".to_owned(),
        },
        Warning {
            reference: "Q9".to_owned(),
            message: "Q9 is not in the circuit".to_owned(),
        },
    ];
    let items = scene::overlay(&circuit, &point, &warnings);
    // A reading for each net that is drawn and was measured, but the
    // ground; one sign for a component, however much is said of it.
    let keys: Vec<&str> = items.iter().map(|item| item.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "reading:net:b",
            "reading:net:c",
            "reading:net:vcc",
            "warning:Q1"
        ]
    );
    let c = &items[1].svg;
    assert!(
        c.contains(">4.50 V</text>") && c.contains("class=\"reach\""),
        "{c}"
    );
    let sign = &items[3].svg;
    assert!(
        sign.contains("<title>Q1 is saturated\nQ1 is &lt;hot&gt;</title>"),
        "{sign}"
    );

    // Nothing of it lies on a symbol or a label of the drawing, nor on
    // another piece of itself.
    let (_, geometry) = Scene::with_geometry(&circuit);
    let over = |a: [f64; 4], b: [f64; 4]| a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1];
    let sign = items[3].bounds;
    for shape in &geometry.shapes {
        if matches!(shape.kind, ShapeKind::Symbol | ShapeKind::Label) {
            assert!(!over(sign, shape.bounds), "the sign is on {shape:?}");
        }
    }
    // The same circuit and the same run give the same pieces.
    assert_eq!(items, scene::overlay(&circuit, &point, &warnings));
}

/// The canvas's palette is the stylesheet's tokens: a picture with the
/// canvas's colours is the colours the canvas shows, and a probe's trace
/// in the analysis pane is the colour of the probe.
#[test]
fn the_canvas_palette_is_the_stylesheets_tokens() {
    use daudio_core::scene::{DARK, STYLE};
    let sheet = include_str!("../../../web/style.css");
    let token = |name: &str| {
        let start = sheet
            .find(&format!("\n  --{name}: "))
            .unwrap_or_else(|| panic!("no token --{name}"));
        let rest = &sheet[start + name.len() + 7..];
        rest[..rest.find(';').unwrap()].to_owned()
    };
    let mut pairs = vec![
        ("well", DARK.paper),
        ("ink", DARK.ink),
        ("faint", DARK.faint),
        ("line", DARK.line),
        ("mark", DARK.mark),
        ("supply", DARK.supply),
        ("ground", DARK.ground),
    ];
    let names: Vec<String> = (0..DARK.probes.len())
        .map(|n| format!("probe-{n}"))
        .collect();
    for (name, colour) in names.iter().zip(DARK.probes) {
        pairs.push((name, colour));
    }
    for (name, colour) in pairs {
        assert_eq!(token(name), colour, "--{name}");
        // And the drawing's own default, for where no page sets it.
        if name != "well" && name != "mark" {
            assert!(
                STYLE.contains(&format!("var(--{name},{colour})")),
                "--{name} in STYLE"
            );
        }
    }
}

#[test]
fn route_draws_the_nets_that_have_no_wire_and_moves_nothing() {
    let (_, overdrive) = read("overdrive.json");
    // A net that is drawn as wires alone, with its wires taken away.
    let bare = overdrive
        .nets
        .iter()
        .find(|net| !net.wires.is_empty() && net.flags.is_empty())
        .expect("a net drawn as wires");
    let unwire: daudio_core::circuit::CircuitOp = serde_json::from_value(
        serde_json::json!({ "op": "unwire", "net": bare.name, "wires": bare.wires }),
    )
    .unwrap();
    let route: daudio_core::circuit::CircuitOp = serde_json::from_str(r#"{"op":"route"}"#).unwrap();
    let (without, _) = overdrive.changed_by(std::slice::from_ref(&unwire)).unwrap();
    let net = |circuit: &Circuit, name: &str| {
        circuit
            .nets
            .iter()
            .find(|net| net.name == name)
            .unwrap()
            .clone()
    };
    assert!(net(&without, &bare.name).wires.is_empty());

    let (after, said) = without.changed_by(std::slice::from_ref(&route)).unwrap();
    // It draws that one and the nets of the ports, which `tidy` leaves
    // named; what runs from one stage to another stays named.
    assert_eq!(said, ["drew 3 nets as wires; 5 are named at their pins"]);
    assert!(!net(&after, &bare.name).wires.is_empty());
    // Nothing moved, and what was drawn is as it was.
    for (was, is) in overdrive.components.iter().zip(&after.components) {
        assert_eq!((was.at, was.rot, was.mirror), (is.at, is.rot, is.mirror));
    }
    for was in without
        .nets
        .iter()
        .filter(|net| !net.wires.is_empty() || !net.flags.is_empty())
    {
        assert_eq!(*was, net(&after, &was.name), "{}", was.name);
    }

    // With nothing left to draw it draws nothing and changes nothing.
    let (again, said) = after.changed_by(&[route]).unwrap();
    assert_eq!(again, after);
    assert_eq!(said, ["drew 0 nets as wires; 5 are named at their pins"]);
}

#[test]
fn a_transcription_is_unverified_until_what_was_checked_is_said() {
    let circuit =
        Circuit::from_json(&fs::read_to_string(fixtures().join("booster.json")).unwrap()).unwrap();
    assert_eq!(circuit.origin, None);
    let op =
        |text: &str| -> daudio_core::circuit::CircuitOp { serde_json::from_str(text).unwrap() };
    // Nothing to check against yet.
    let refused = circuit
        .changed_by(&[op(r#"{"op": "checked", "what": "the collector at 4.5 V"}"#)])
        .unwrap_err();
    assert_eq!(
        refused.message,
        "the circuit has no origin to be checked against; say where it came from first, with \
         `origin`"
    );
    let refused = circuit
        .changed_by(&[op(
            r#"{"op": "origin", "source": "a page", "how": "copied"}"#,
        )])
        .unwrap_err();
    assert_eq!(
        refused.message,
        "`copied` is not a way a circuit comes here; it is file or transcribed"
    );

    let (transcribed, said) = circuit
        .changed_by(&[op(
            r#"{"op": "origin", "source": "https://example.org/booster", "how": "transcribed"}"#,
        )])
        .unwrap();
    assert_eq!(
        said,
        [
            "unverified: transcribed from https://example.org/booster, and not yet checked against it"
        ]
    );
    assert!(transcribed.origin.as_ref().unwrap().unverified());
    assert_eq!(transcribed.problems(), Vec::new());
    assert!(
        transcribed
            .summary()
            .lines()
            .nth(1)
            .is_some_and(|line| line.starts_with("unverified: transcribed from")),
        "{}",
        transcribed.summary()
    );
    // The file says it, and reads back the same.
    let text = transcribed.to_json();
    assert!(
        text.contains(
            "\n  \"origin\": {\"source\": \"https://example.org/booster\", \"how\": \
             \"transcribed\"},\n"
        ),
        "{text}"
    );
    assert_eq!(Circuit::from_json(&text).unwrap(), transcribed);

    let (checked, said) = transcribed
        .changed_by(&[op(
            r#"{"op": "checked", "what": "the collector rests at 4.4 V against 4.5 V"}"#,
        )])
        .unwrap();
    assert_eq!(
        said,
        [
            "transcribed from https://example.org/booster; checked: the collector rests at 4.4 V \
          against 4.5 V"
        ]
    );
    assert!(!checked.origin.as_ref().unwrap().unverified());
    assert_eq!(Circuit::from_json(&checked.to_json()).unwrap(), checked);
    // Said again, it is unverified again; a file is never unverified.
    let (again, _) = checked
        .changed_by(&[op(
            r#"{"op": "origin", "source": "https://example.org/other", "how": "transcribed"}"#,
        )])
        .unwrap();
    assert!(again.origin.as_ref().unwrap().unverified());
    let (file, said) = checked
        .changed_by(&[op(
            r#"{"op": "origin", "source": "booster.cir", "how": "file"}"#,
        )])
        .unwrap();
    assert_eq!(said, ["read from a file of booster.cir"]);
    assert!(!file.origin.as_ref().unwrap().unverified());
}

/// The single sheet is another arrangement of the same circuit: a
/// change to it leaves the staged drawing alone and the other way
/// round, what the circuit loses it loses in both, and a circuit that
/// keeps none is given one that the first change to it keeps.
#[test]
fn a_text_with_a_control_character_is_said_and_drawn_without_it() {
    // Every text of a file given characters that nothing shows: what is
    // wrong is said in lines that can be shown, and what is drawn holds
    // none of them, since a drawing that does is read by nothing.
    use daudio_core::scene::{self, Scene, Sheet};
    const MORE: &str = "\u{1}\u{1b}\u{7f}\u{ffff}\r";
    fn spoil(value: &mut Value) {
        match value {
            Value::String(text) => text.push_str(MORE),
            Value::Array(items) => items.iter_mut().for_each(spoil),
            Value::Object(fields) => fields.values_mut().for_each(spoil),
            _ => {}
        }
    }
    let unshown = |text: &str| {
        text.chars()
            .find(|c| (c.is_control() && *c != '\n') || *c == '\u{ffff}')
    };
    for name in [
        "booster.json",
        "overdrive.json",
        "tube-amp.json",
        "power-amp.json",
    ] {
        let text = fs::read_to_string(fixtures().join(name)).unwrap();
        let mut value: Value = serde_json::from_str(&text).unwrap();
        spoil(&mut value);
        let circuit = Circuit::from_json(&value.to_string()).unwrap();
        let said = circuit.problems();
        for field in ["name: ", "description: ", "stages."] {
            assert!(
                said.iter().any(|problem| {
                    let line = problem.to_string();
                    line.starts_with(field) && line.contains("holds a control character (U+0001)")
                }),
                "{name}: nothing said of {field}"
            );
        }
        for problem in &said {
            let line = problem.to_string();
            assert_eq!(unshown(&line), None, "{name}: {line:?}");
            assert!(!line.contains('\n'), "{name}: {line:?}");
        }
        for arrangement in [Arrangement::Staged, Arrangement::Single] {
            let shown = circuit.arranged(arrangement);
            assert_eq!(unshown(&Scene::of(&shown).to_svg()), None, "{name}");
            let sheet = Sheet {
                stage: None,
                palette: scene::DARK,
                title: None,
            };
            let picture = scene::picture(&shown, &sheet).unwrap();
            assert_eq!(unshown(&picture.svg), None, "{name}");
        }
    }
    // A description may run over lines; a name may not.
    let text = fs::read_to_string(fixtures().join("booster.json")).unwrap();
    let mut value: Value = serde_json::from_str(&text).unwrap();
    value["description"] = Value::from("One transistor.\nA volume control.");
    assert_eq!(said(&value.to_string()), Vec::<String>::new());
    value["name"] = Value::from("Boo\nster");
    assert_eq!(
        said(&value.to_string()),
        [
            "name: holds a control character (U+000A), which nothing can show; write the text without it"
        ]
    );
}

#[test]
fn the_single_sheet_is_changed_apart_from_the_staged_drawing() {
    use daudio_core::circuit::CircuitOp;
    use daudio_core::layout::lint;
    let ops = |text: &str| -> Vec<CircuitOp> { serde_json::from_str(text).unwrap() };
    let staged = |circuit: &Circuit| {
        let mut circuit = circuit.clone();
        circuit.single = None;
        circuit.to_json()
    };
    let (text, booster) = read("booster.json");
    assert_eq!(booster.shows(), Arrangement::Staged);
    assert_eq!(Circuit::from_json(&text).unwrap().to_json(), text);

    // A copy to look at holds the other arrangement's places, and going
    // back gives the circuit again.
    let single = booster.arranged(Arrangement::Single);
    assert_eq!(single.shows(), Arrangement::Single);
    assert_ne!(single.components[0].at, booster.components[0].at);
    assert_eq!(single.arranged(Arrangement::Staged).to_json(), text);
    assert_eq!(booster.arranged(Arrangement::Staged), booster);

    // A change to the single sheet.
    let (changed, said) = booster
        .changed_by(&ops(
            r#"[{"op": "move", "item": "R1", "at": [40, 40], "sheet": "single"},
                {"op": "rotate", "item": "R1", "rot": 90, "sheet": "single"}]"#,
        ))
        .unwrap();
    assert!(
        said.iter()
            .all(|said| said.ends_with(", on the single sheet")),
        "{said:?}"
    );
    assert_eq!(staged(&changed), staged(&booster));
    let place = |circuit: &Circuit, reference: &str| {
        let placed = circuit
            .single
            .as_ref()
            .unwrap()
            .components
            .iter()
            .find(|placed| placed.reference == reference)
            .unwrap();
        (placed.at, placed.rot)
    };
    assert_eq!(place(&changed, "R1"), ([40, 40], 90));
    assert_eq!(place(&changed, "C1"), place(&booster, "C1"));
    assert_eq!(Circuit::from_json(&changed.to_json()).unwrap(), changed);

    // A change to the staged drawing, with the word or without.
    for sheet in ["", r#", "sheet": "staged""#] {
        let (moved, said) = changed
            .changed_by(&ops(&format!(
                r#"[{{"op": "move", "item": "R1", "at": [3, 3]{sheet}}}]"#
            )))
            .unwrap();
        assert!(!said[0].contains("single"), "{said:?}");
        assert_eq!(moved.single, changed.single);
        assert_ne!(staged(&moved), staged(&changed));
    }

    // What the circuit loses, both drawings lose; a net renamed is
    // drawn under its new name in both.
    let (removed, _) = changed
        .changed_by(&ops(r#"[{"op": "remove", "ref": "R1"}]"#))
        .unwrap();
    let places = removed.single.as_ref().unwrap();
    assert!(
        !places
            .components
            .iter()
            .any(|placed| placed.reference == "R1")
    );
    assert!(
        !removed
            .problems()
            .iter()
            .any(|problem| problem.at.starts_with("single"))
    );
    let drawn = booster
        .single
        .as_ref()
        .unwrap()
        .nets
        .iter()
        .find(|drawn| !drawn.wires.is_empty() && drawn.name != "gnd" && drawn.name != "vcc")
        .unwrap();
    let (renamed, _) = booster
        .changed_by(&ops(&format!(
            r#"[{{"op": "rename_net", "from": "{}", "to": "elsewhere"}}]"#,
            drawn.name
        )))
        .unwrap();
    let places = renamed.single.as_ref().unwrap();
    assert!(!places.nets.iter().any(|other| other.name == drawn.name));
    assert_eq!(
        places
            .nets
            .iter()
            .find(|other| other.name == "elsewhere")
            .map(|other| &other.wires),
        Some(&drawn.wires)
    );
    assert!(renamed.problems().is_empty(), "{:?}", renamed.problems());
    for arrangement in [Arrangement::Staged, Arrangement::Single] {
        assert!(
            !lint(&renamed.arranged(arrangement))
                .iter()
                .any(|finding| finding.rule == "loose"),
            "{arrangement:?}"
        );
    }

    // A circuit that keeps no single sheet has one to look at, the same
    // every time, and the first change to it keeps that one, changed.
    let mut bare = booster.clone();
    bare.single = None;
    let shown = bare.arranged(Arrangement::Single);
    assert_eq!(shown, bare.arranged(Arrangement::Single));
    assert_eq!(lint(&shown), Vec::new());
    assert!(bare.single.is_none());
    let (kept, _) = bare
        .changed_by(&ops(
            r#"[{"op": "rotate", "item": "R1", "rot": 90, "sheet": "single"}]"#,
        ))
        .unwrap();
    for component in &shown.components {
        let (at, rot) = place(&kept, &component.reference);
        assert_eq!(Some(at), component.at, "{}", component.reference);
        if component.reference != "R1" {
            assert_eq!(rot, component.rot, "{}", component.reference);
        }
    }
    assert_eq!(place(&kept, "R1").1, 90);

    // What is no arrangement, and what is no change to a drawing.
    let refused = |text: &str| booster.changed_by(&ops(text)).unwrap_err().to_string();
    assert_eq!(
        refused(r#"[{"op": "tidy", "sheet": "folded"}]"#),
        "\"folded\" is not an arrangement; use staged or single; nothing was changed"
    );
    assert_eq!(
        refused(r#"[{"op": "tidy", "stage": "gain", "sheet": "single"}]"#),
        "the single sheet is laid out whole: leave the stage out; nothing was changed"
    );
    let add: CircuitOp =
        serde_json::from_str(r#"{"op": "add", "ref": "R9", "kind": "resistor", "value": "1k"}"#)
            .unwrap();
    assert!(
        add.clone()
            .on_sheet(Some("single".to_owned()))
            .unwrap_err()
            .starts_with("`add` is not a change to the drawing: ")
    );
    assert_eq!(add.clone().on_sheet(None).unwrap(), add);
    assert!(
        serde_json::from_str::<CircuitOp>(
            r#"{"op": "add", "ref": "R9", "kind": "resistor", "sheet": "single"}"#
        )
        .is_err()
    );
}

/// Every `rot` of a file set to one figure, and every place (an `at`, a
/// wire's ends) to another.
fn spoiled(text: &str, rot: u64, place: i64) -> String {
    // The other way from the origin, as far as a file's number goes.
    fn other(place: i64) -> i64 {
        (-place).min(i64::from(i32::MAX))
    }
    fn walk(value: &mut Value, rot: u64, place: i64) {
        match value {
            Value::Object(fields) => {
                for (name, field) in fields.iter_mut() {
                    match name.as_str() {
                        "rot" => *field = Value::from(rot),
                        "at" => *field = Value::from(vec![place, other(place)]),
                        "wires" => {
                            for wire in field.as_array_mut().unwrap() {
                                *wire = Value::from(vec![place, place, other(place), 0]);
                            }
                        }
                        _ => walk(field, rot, place),
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| walk(item, rot, place)),
            _ => {}
        }
    }
    let mut value: Value = serde_json::from_str(text).unwrap();
    walk(&mut value, rot, place);
    value.to_string()
}

#[test]
fn a_file_with_any_rotation_and_any_place_is_drawn_and_said_to_be_wrong() {
    use daudio_core::circuit::CircuitOp;
    use daudio_core::layout::lint;
    use daudio_core::scene::{self, Scene, Sheet};

    let largest = i64::from(i32::MAX);
    let far = i64::from(daudio_core::circuit::FARTHEST);
    for name in ["booster.json", "overdrive.json", "tube-amp.json"] {
        let text = fs::read_to_string(fixtures().join(name)).unwrap();
        for (rot, place) in [
            (360, 0),
            (45, 7),
            (361, -3),
            (u64::from(u16::MAX), largest),
            (270, -largest),
            (90, far + 1),
            (0, -1 - largest),
        ] {
            let what = format!("{name} with every rot {rot} and every place {place}");
            let circuit = Circuit::from_json(&spoiled(&text, rot, place))
                .unwrap_or_else(|error| panic!("{what}: {error}"));

            // A figure no place can hold is refused where the file is
            // read, with where it is.
            let beyond = text.replacen("\"at\": [", "\"at\": [2147483648, ", 1);
            assert_ne!(beyond, text);
            let refused = Circuit::from_json(&beyond).unwrap_err().to_string();
            assert!(refused.contains("line "), "{refused}");

            // It is said to be wrong, by what is wrong with it.
            let said: Vec<String> = circuit.problems().iter().map(ToString::to_string).collect();
            let rotation = said.iter().any(|line| line.contains("is not a rotation"));
            let off = said.iter().any(|line| line.contains("is off the sheet"));
            assert_eq!(
                rotation,
                !matches!(rot, 0 | 90 | 180 | 270),
                "{what}: {said:#?}"
            );
            assert_eq!(off, place.abs() > far, "{what}: {said:#?}");

            // And drawn all the same, each way it is drawn, with every
            // figure of the drawing one that can be written.
            for arrangement in [Arrangement::Staged, Arrangement::Single] {
                let shown = circuit.arranged(arrangement);
                let drawn = Scene::of(&shown);
                assert!(
                    drawn.bounds.iter().all(|edge| edge.is_finite()),
                    "{what}: {:?}",
                    drawn.bounds
                );
                assert!(!drawn.to_svg().contains("NaN"), "{what}");
                lint(&shown);
                let sheet = Sheet {
                    stage: None,
                    palette: scene::DARK,
                    title: None,
                };
                scene::picture(&shown, &sheet).unwrap_or_else(|error| panic!("{what}: {error}"));
            }

            // What lays a circuit out starts from the same drawing: each
            // is carried out or refused in words.
            for op in [
                r#"{"op":"route"}"#,
                r#"{"op":"route","sheet":"single"}"#,
                r#"{"op":"tidy"}"#,
                r#"{"op":"tidy","sheet":"single"}"#,
            ] {
                let op: CircuitOp = serde_json::from_str(op).unwrap();
                let _ = circuit.changed_by(&[op]);
            }
        }
    }
}

#[test]
fn a_wire_from_one_end_of_the_sheet_to_the_other_does_not_keep_the_router() {
    use daudio_core::circuit::{CircuitOp, FARTHEST};

    // The booster with nothing drawn but one slanted wire as long as a
    // sheet may be wide: the router takes of it what lies where it looks
    // for ways, not its whole box, which is a million million places.
    let (_, mut circuit) = read("booster.json");
    for net in &mut circuit.nets {
        net.wires.clear();
    }
    let ground = circuit
        .nets
        .iter_mut()
        .find(|net| net.class == "ground")
        .unwrap();
    ground
        .wires
        .push([-FARTHEST, -FARTHEST, FARTHEST, FARTHEST - 1]);
    assert!(
        !circuit
            .problems()
            .iter()
            .any(|problem| problem.to_string().contains("off the sheet")),
        "{:?}",
        circuit.problems()
    );
    let route: CircuitOp = serde_json::from_str(r#"{"op":"route"}"#).unwrap();
    let (routed, _) = circuit.changed_by(&[route]).unwrap();
    assert!(
        routed
            .nets
            .iter()
            .any(|net| net.class == "signal" && !net.wires.is_empty()),
        "nothing was drawn"
    );
}

#[test]
fn the_reference_circuits_are_on_the_sheet() {
    for name in [
        "booster.json",
        "overdrive.json",
        "tube-amp.json",
        "power-amp.json",
    ] {
        let (_, circuit) = read(name);
        assert!(
            !circuit
                .problems()
                .iter()
                .any(|problem| problem.to_string().contains("off the sheet")),
            "{name}"
        );
    }
}

#[test]
fn a_position_with_a_quote_a_backslash_or_a_control_character_is_written_as_it_was_read() {
    // A switch's position is a text like any other: written between
    // bare quotes it made a file that was not JSON, or one with a key
    // nobody wrote.
    let text = fs::read_to_string(fixtures().join("booster.json")).unwrap();
    for position in [
        "o\"n",
        "back\\slash",
        "a\ttab and a\nline",
        "\u{1}\u{1f}",
        "on\", \"name\": \"x",
        "é ω 音",
    ] {
        let mut value: Value = serde_json::from_str(&text).unwrap();
        let switch = value["controls"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|control| control["ref"] == "SW1")
            .expect("the booster has a switch");
        switch["setting"] = Value::from(position);
        let circuit = Circuit::from_json(&value.to_string()).unwrap();
        let written = circuit.to_json();
        let back = Circuit::from_json(&written)
            .unwrap_or_else(|error| panic!("{position:?} was written as {written}: {error}"));
        assert_eq!(back, circuit, "{position:?}");
        // And written the one way: the same bytes from what was read back.
        assert_eq!(back.to_json(), written, "{position:?}");
        let read: Value = serde_json::from_str(&written).unwrap();
        let kept = read["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|control| control["ref"] == "SW1")
            .unwrap();
        assert_eq!(kept["setting"], position);
        assert_eq!(kept["name"], switch_name(&text), "{position:?}");
    }
}

fn switch_name(text: &str) -> Value {
    let value: Value = serde_json::from_str(text).unwrap();
    value["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|control| control["ref"] == "SW1")
        .unwrap()["name"]
        .clone()
}

#[test]
fn every_text_of_a_file_is_written_through_the_one_quoting() {
    // Every string a file holds, a name of a field of pins among them,
    // given a quote, a backslash, a line's end and a control character:
    // what is written reads back as what was read.
    fn spoil(value: &mut Value) {
        const MORE: &str = "\"\\\n\u{1}";
        match value {
            Value::String(text) => text.push_str(MORE),
            Value::Array(items) => items.iter_mut().for_each(spoil),
            Value::Object(fields) => {
                if let Some(Value::Object(pins)) = fields.get_mut("pins") {
                    *pins = std::mem::take(pins)
                        .into_iter()
                        .map(|(pin, net)| (format!("{pin}{MORE}"), net))
                        .collect();
                }
                fields.values_mut().for_each(spoil);
            }
            _ => {}
        }
    }
    for name in [
        "booster.json",
        "overdrive.json",
        "tube-amp.json",
        "power-amp.json",
    ] {
        let text = fs::read_to_string(fixtures().join(name)).unwrap();
        let mut value: Value = serde_json::from_str(&text).unwrap();
        spoil(&mut value);
        let circuit = Circuit::from_json(&value.to_string())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let written = circuit.to_json();
        let back = Circuit::from_json(&written)
            .unwrap_or_else(|error| panic!("{name} was written as what is not read: {error}"));
        assert_eq!(back, circuit, "{name}");
        assert_eq!(back.to_json(), written, "{name}");
    }
}
