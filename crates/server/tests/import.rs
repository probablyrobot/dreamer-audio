//! A netlist that is brought in is the same circuit: each of the three
//! reference netlists of `fixtures/spice/`, read into a circuit and
//! written out again as this workbench writes a netlist, rests where the
//! original rests.

use std::collections::BTreeMap;
use std::fs;
use std::time::Duration;

use daudio_core::circuit::Circuit;
use daudio_core::import::{Asked, kicad, ltspice, spice};
use daudio_core::layout::lint;
use daudio_core::models::Library;
use daudio_core::netlist::{NameMap, Netlist, Options, netlist};
use daudio_server::sim::{Analysis, Ngspice, Request, Runner};
use tempfile::TempDir;

fn ngspice() -> bool {
    let found = Ngspice::at("ngspice".into()).is_ok();
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice on this computer");
    }
    found
}

fn fixture(path: &str) -> String {
    fs::read_to_string(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// Every node's voltage at rest.
async fn at_rest(runner: &Runner, netlist: Netlist) -> BTreeMap<String, f64> {
    let outcome = runner
        .run(Request {
            project: None,
            name: "rest".to_owned(),
            netlist,
            analysis: Analysis {
                lines: vec![".op".to_owned()],
                ..Analysis::default()
            },
            limit: Duration::from_secs(120),
        })
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    outcome.plots[0]
        .vectors
        .iter()
        .filter_map(|vector| {
            let node = vector.name.strip_prefix("v(")?.strip_suffix(')')?;
            Some((node.to_owned(), vector.real[0]))
        })
        .collect()
}

/// How far apart two voltages may be: a thousandth of the larger, or a
/// millivolt. What differs between the two decks is small and known: a
/// potentiometer's ends (the file adds 1 Ω to each half, this workbench a
/// hundred-thousandth of the track), the transformer's primary (45.05 Ω a
/// half from `3.4k`, where the file has 45), and the 1 GΩ the output port
/// is given.
fn near(theirs: f64, ours: f64) -> bool {
    (theirs - ours).abs() <= 1e-3_f64.max(theirs.abs().max(ours.abs()) * 1e-3)
}

#[tokio::test]
async fn the_reference_netlists_come_in_as_circuits_that_rest_where_the_originals_do() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    let models = fixture("crates/core/models/generic.lib");
    for (name, parts, nets_at_least) in [
        ("overdrive", 38, 20),
        ("tube-amp", 81, 45),
        ("power-amp", 174, 100),
    ] {
        let text = fixture(&format!("fixtures/spice/{name}.cir"));
        let read = spice::read(&text, Library::generic(), &Asked::default()).unwrap();
        assert_eq!(read.left, Vec::<String>::new(), "{name}");
        assert_eq!(read.needs, Vec::<String>::new(), "{name}");
        let empty = Circuit::from_json("{\"format\": 1, \"name\": \"empty\"}").unwrap();
        let (circuit, _) = empty.changed_by(&read.ops).unwrap();
        assert_eq!(circuit.components.len(), parts, "{name}");
        assert_eq!(circuit.problems(), Vec::new(), "{name}");
        // It is drawn, and the drawing reads well.
        assert!(circuit.components.iter().all(|part| part.at.is_some()));
        let findings = lint(&circuit);
        assert!(findings.is_empty(), "{name}: {findings:?}");

        // The original, as the file's own note says to run it: the
        // models, the circuit, and its input held at nothing.
        let original = Netlist {
            text: format!("* {name}, as it was written\n{models}\n{text}\nVIN in 0 DC 0\n"),
            map: NameMap::default(),
            pspice: false,
        };
        let theirs = at_rest(&runner, original).await;
        let made = netlist(&circuit, Library::generic(), Options::default()).unwrap();
        let map = made.map.clone();
        let ours = at_rest(&runner, made).await;
        let mut compared = 0;
        for net in &circuit.nets {
            let Some(node) = map.node_of(&net.name) else {
                continue;
            };
            let (Some(theirs), Some(ours)) = (theirs.get(&net.name), ours.get(node)) else {
                continue;
            };
            compared += 1;
            assert!(
                near(*theirs, *ours),
                "{name}: {} rests at {ours} V here and at {theirs} V in the original",
                net.name
            );
        }
        assert!(
            compared >= nets_at_least,
            "{name}: only {compared} nets compared"
        );
    }
}

#[tokio::test]
async fn our_sample_schematics_come_in_as_circuits_that_rest_where_their_netlists_do() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    let models = fixture("crates/core/models/generic.lib");
    // Each schematic with how many parts it gives, how many of its nets
    // are compared, and a net that does not rest at nothing: a circuit
    // that was joined wrongly would not put it there.
    for (form, name, parts, nets, telling, between) in [
        ("ltspice", "booster", 9, 6, "c", (2.0, 8.0)),
        ("ltspice", "clipper", 14, 11, "d", (0.3, 0.8)),
        ("ltspice", "leftovers", 4, 3, "out", (4.4, 4.6)),
        ("kicad", "booster", 9, 5, "c", (2.0, 8.0)),
        ("kicad", "preamp", 13, 7, "o", (4.4, 4.6)),
    ] {
        let read = if form == "kicad" {
            let text = fixture(&format!("fixtures/import/kicad/{name}.kicad_sch"));
            let mut sheets = kicad::Sheets::default();
            for sheet in kicad::sheets_of(&text).unwrap() {
                sheets.add(&sheet, fixture(&format!("fixtures/import/kicad/{sheet}")));
            }
            kicad::read(&text, name, &sheets, Library::generic(), &Asked::default())
                .unwrap()
                .0
        } else {
            let text = fixture(&format!("fixtures/import/ltspice/{name}.asc"));
            ltspice::read(
                &text,
                &ltspice::Symbols::default(),
                Library::generic(),
                &Asked::default(),
            )
            .unwrap()
        };
        assert_eq!(read.needs, Vec::<String>::new(), "{name}");
        let empty = Circuit::from_json("{\"format\": 1, \"name\": \"empty\"}").unwrap();
        let (circuit, _) = empty.changed_by(&read.ops).unwrap();
        assert_eq!(circuit.components.len(), parts, "{name}");
        assert_eq!(circuit.problems(), Vec::new(), "{name}");
        assert!(circuit.components.iter().all(|part| part.at.is_some()));
        let findings = lint(&circuit);
        assert!(findings.is_empty(), "{name}: {findings:?}");

        // The netlist the schematic stands for, written by hand beside
        // it, with its input held at nothing.
        let written = fixture(&format!("fixtures/import/{form}/{name}.cir"));
        let original = Netlist {
            text: format!("* {name}, as it was written\n{models}\n{written}\nVIN in 0 DC 0\n"),
            map: NameMap::default(),
            pspice: false,
        };
        let theirs = at_rest(&runner, original).await;
        let made = netlist(&circuit, Library::generic(), Options::default()).unwrap();
        let map = made.map.clone();
        let ours = at_rest(&runner, made).await;
        let mut compared = 0;
        for net in &circuit.nets {
            let Some(node) = map.node_of(&net.name) else {
                continue;
            };
            let (Some(theirs), Some(ours)) = (theirs.get(&net.name), ours.get(node)) else {
                continue;
            };
            compared += 1;
            assert!(
                near(*theirs, *ours),
                "{name}: {} rests at {ours} V here and at {theirs} V in its netlist",
                net.name
            );
        }
        assert_eq!(compared, nets, "{name}");
        let rests = ours[map.node_of(telling).unwrap()];
        assert!(
            rests > between.0 && rests < between.1,
            "{name}: {telling} rests at {rests} V"
        );
    }
}
