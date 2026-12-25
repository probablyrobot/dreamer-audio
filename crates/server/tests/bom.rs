//! The bill of materials of a reference circuit, with what a real run at
//! rest says its parts must withstand; and the file of what a project
//! keeps for it. The test that runs the circuit needs ngspice and is
//! skipped with a note where there is none, except under
//! `DAUDIO_SIM_TESTS=required`.

use std::fs;

use daudio_core::ProjectPath;
use daudio_core::bom::{BomOp, FILE, Kept, Price};
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_core::parts::seed;
use daudio_server::bom::{BomError, at_rest, edit, kept, of};
use daudio_server::sim::{Ngspice, Runner};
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

fn fixture(name: &str) -> Circuit {
    let path = format!(
        "{}/../../fixtures/circuits/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    Circuit::from_json(&fs::read_to_string(&path).unwrap()).unwrap()
}

fn choose(circuit: &mut Circuit, reference: &str, part: &str) {
    circuit
        .components
        .iter_mut()
        .find(|component| component.reference == reference)
        .unwrap()
        .part = Some(part.to_owned());
}

#[tokio::test]
async fn a_capacitor_chosen_below_the_voltage_the_run_shows_is_flagged() {
    if !ngspice() {
        return;
    }
    // The tube amplifier's C19 couples a phase inverter plate, a few
    // hundred volts up, to an output grid held below ground by the bias
    // supply. A 63 V film capacitor is chosen for it, and a 630 V one for
    // its twin on the other side.
    let directory = TempDir::new().unwrap();
    let mut circuit = fixture("tube-amp");
    choose(&mut circuit, "C19", "C-FILM-63V");
    choose(&mut circuit, "C20", "C-PP-630V");
    fs::write(directory.path().join("circuit.json"), circuit.to_json()).unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    let point = at_rest(
        &runner,
        Library::generic(),
        directory.path(),
        &ProjectPath::root(),
    )
    .await
    .unwrap();

    let bom = of(directory.path(), &circuit, &seed(), Some(&point)).unwrap();
    assert!(bom.measured);
    let line = |reference: &str| {
        bom.lines
            .iter()
            .find(|line| line.refs.iter().any(|have| have == reference))
            .unwrap_or_else(|| panic!("no line of {reference}"))
    };

    // What the line says C19 sees is what the run found between its two
    // nets, to the last digit: the list measures nothing of its own.
    let across = (point.nets["p3a"] - point.nets["go1"]).abs();
    let c19 = line("C19");
    assert_eq!(c19.refs, ["C19"]);
    let need = &c19.needs[0];
    assert_eq!(
        (need.what.as_str(), need.at.as_str(), need.rating),
        ("voltage", "C19", Some(63.0))
    );
    assert!(
        (need.seen - across).abs() < 1e-9,
        "{} and {across}",
        need.seen
    );
    // A plate of a tube amplifier is far above 63 V, whatever the models.
    assert!(across > 150.0, "C19 sees only {across} V");
    let marks: Vec<&str> = c19.marks.iter().map(|mark| mark.kind.as_str()).collect();
    assert_eq!(marks, ["under_rated", "no_price"]);
    assert!(
        c19.marks[0]
            .message
            .starts_with("C-FILM-63V is rated 63 V, and C19 sees "),
        "{}",
        c19.marks[0].message
    );

    // The 630 V one holds, with room.
    let c20 = line("C20");
    assert_eq!(c20.needs[0].rating, Some(630.0));
    let marks: Vec<&str> = c20.marks.iter().map(|mark| mark.kind.as_str()).collect();
    assert_eq!(marks, ["no_price"]);

    // The tubes are chosen in the fixture, and run within their plates'
    // ratings; the unchosen filter capacitors are asked for by voltage.
    for tube in ["V1", "V4"] {
        let line = line(tube);
        let need = &line.needs[0];
        assert_eq!(need.what, "power");
        assert!(
            need.rating.is_some_and(|rating| rating >= need.seen),
            "{need:?}"
        );
        assert!(!line.marks.iter().any(|mark| mark.kind == "under_rated"));
    }
    let filter = line("C1");
    assert!(
        filter.description.starts_with("any 50u capacitor, ")
            && filter.description.ends_with(" V or more"),
        "{}",
        filter.description
    );
    assert!(filter.needs[0].wanted > filter.needs[0].seen);
    // The supplies of the simulation are not things to buy.
    assert!(bom.lines.iter().all(|line| !line.kind.ends_with("_source")));
}

#[test]
fn what_a_project_keeps_is_written_only_when_it_changes() {
    let directory = TempDir::new().unwrap();
    let circuit = fixture("booster");
    let catalogue = seed();
    let file = directory.path().join(FILE);
    let change = |ops: &[BomOp]| edit(directory.path(), &circuit, &catalogue, ops);

    // No file is nothing kept, and a change that keeps nothing makes none.
    assert_eq!(kept(directory.path()).unwrap(), Kept::default());
    change(&[BomOp::Fit {
        refs: vec!["C3".to_owned()],
        fit: true,
    }])
    .unwrap();
    assert!(!file.exists());

    let price = BomOp::Price {
        reference: "Q1".to_owned(),
        price: Some(Price {
            each: "0.35".to_owned(),
            currency: "EUR".to_owned(),
            date: "2026-12-25".to_owned(),
            source: "an invoice".to_owned(),
        }),
    };
    let unfit = BomOp::Fit {
        refs: vec!["C3".to_owned()],
        fit: false,
    };
    assert_eq!(
        change(&[price.clone(), unfit.clone()]).unwrap(),
        [
            "the line of Q1 costs 0.35 EUR each (an invoice, 2026-12-25)",
            "C3 is not fitted"
        ]
    );
    let written = fs::read_to_string(&file).unwrap();
    assert_eq!(
        written,
        "{\n  \"format\": 1,\n  \"devices\": {\n    \"C3\": {\n      \"fit\": false\n    }\n  \
         },\n  \"prices\": {\n    \"part:2n5088\": {\n      \"each\": \"0.35\",\n      \
         \"currency\": \"EUR\",\n      \"date\": \"2026-12-25\",\n      \"source\": \"an \
         invoice\"\n    }\n  }\n}\n"
    );
    let bom = of(directory.path(), &circuit, &catalogue, None).unwrap();
    assert_eq!(bom.totals[0].amount, "0.35");
    assert_eq!(bom.count, 7);

    // The same again changes nothing, and the file is not touched.
    let before = fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    change(&[price, unfit]).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);

    // All of a list of changes or none of it.
    let refused = change(&[
        BomOp::Note {
            refs: vec!["R1".to_owned()],
            note: "metal film".to_owned(),
        },
        BomOp::RemoveExtra {
            id: "enclosure".to_owned(),
        },
    ])
    .unwrap_err();
    assert_eq!(
        refused,
        BomError::Refused(
            "change 2: there is no extra line `enclosure`; nothing was changed".to_owned()
        )
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), written);
    assert_eq!(
        change(&[]).unwrap_err(),
        BomError::Refused("no change was given".to_owned())
    );

    // A file that is not one is said, with its name, and not replaced.
    fs::write(&file, "{\"format\": 2}").unwrap();
    let problem = kept(directory.path()).unwrap_err().to_string();
    assert!(
        problem.ends_with("bom.json: it is in format 2, and this dreamer-audio reads format 1"),
        "{problem}"
    );
    assert!(change(&[BomOp::RemoveExtra { id: "x".to_owned() }]).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{\"format\": 2}");
}
