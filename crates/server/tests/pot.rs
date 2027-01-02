//! A potentiometer as it is made: where its value or its part's record
//! states how much of its track is under the wiper at half a turn, and
//! what is left at its ends, ngspice and the live engine both have that
//! track, at every turn of the knob. The runs need ngspice and are
//! skipped with a note where there is none, except under
//! `DAUDIO_SIM_TESTS=required`.

use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::analysis::Analysis;
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_core::parts::Part;
use daudio_server::sim::analyses::run_on;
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

/// A volume control by itself: the input on pin 3, the ground on pin 1,
/// the output on the wiper, into 100 MΩ.
fn circuit(value: &str, turn: f64) -> Circuit {
    let text = serde_json::json!({
        "format": 1, "name": "Volume",
        "components": [
            {"ref": "RV1", "kind": "potentiometer", "value": value, "part": "P-A15",
             "pins": {"1": "gnd", "2": "out", "3": "in"}},
        ],
        "nets": [{"name": "gnd", "class": "ground"}],
        "controls": [{"ref": "RV1", "name": "Volume", "setting": turn}],
        "ports": [
            {"name": "in", "kind": "input", "net": "in", "source": {"kind": "ideal"}},
            {"name": "out", "kind": "output", "net": "out",
             "load": {"kind": "resistive", "resistance": "100M"}},
        ],
    });
    Circuit::from_json(&text.to_string()).unwrap()
}

fn library() -> Library {
    Library::generic().clone().with_parts(&[Part {
        id: "P-A15".to_owned(),
        kind: "potentiometer".to_owned(),
        params: [
            ("taper_mid".to_owned(), "15%".to_owned()),
            ("end_resistance".to_owned(), "50".to_owned()),
        ]
        .into(),
        ..Part::default()
    }])
}

fn played(circuit: &Circuit, library: &Library) -> f64 {
    let live = daudio_server::live::compile(circuit, library, 48_000.0, None, None).unwrap();
    20.0 * daudio_server::live::response(&live.model, &[], &[1e3])[0].log10()
}

#[tokio::test]
async fn a_track_with_a_stated_mid_point_is_the_same_in_ngspice_and_in_the_live_engine() {
    let with = library();
    // At half a turn 15 % of the track is under the wiper, where the
    // usual logarithmic track has 10 %: 3.5 dB more.
    let half = played(&circuit("100k log", 0.5), &with);
    assert!((half - 20.0 * 0.15_f64.log10()).abs() < 0.02, "{half}");
    let usual = played(&circuit("100k log", 0.5), Library::generic());
    assert!((usual + 20.0).abs() < 0.02, "{usual}");
    // The value's own goes before the part's.
    let own = played(&circuit("100k log mid=25%", 0.5), &with);
    assert!((own - 20.0 * 0.25_f64.log10()).abs() < 0.02, "{own}");
    // Turned all the way down, what is left is the part's 50 Ω of
    // 100 kΩ and not ours of 1 Ω: 66 dB down and not 100.
    let down = played(&circuit("100k log", 0.0), &with);
    assert!((down + 66.0).abs() < 0.1, "{down}");
    let down_usual = played(&circuit("100k log", 0.0), Library::generic());
    assert!((down_usual + 100.0).abs() < 0.1, "{down_usual}");
    // A model that plays is turned, not made again: the knob follows
    // the same law there.
    let live = daudio_server::live::compile(&circuit("100k log", 0.5), &with, 48_000.0, None, None)
        .unwrap();
    let mut turned = Vec::new();
    for turn in [0.0, 0.2, 0.5, 0.8, 1.0] {
        let there = daudio_server::live::response(&live.model, &[(0, turn)], &[1e3])[0];
        let made = played(&circuit("100k log", turn), &with);
        assert!((20.0 * there.log10() - made).abs() < 1e-6, "{turn}");
        turned.push((turn, made));
    }
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    let analysis: Analysis = serde_json::from_str(
        r#"{"name": "ac", "kind": "ac", "start": "1k", "stop": "2k", "points": 5}"#,
    )
    .unwrap();
    for (turn, ours) in turned {
        let report = run_on(
            &runner,
            &with,
            &daudio_server::sounds::Library::starter_only(),
            circuit("100k log", turn),
            Path::new(""),
            &ProjectPath::root(),
            &analysis,
        )
        .await
        .unwrap();
        assert_eq!(
            report.notes,
            [
                "run as made: RV1 with 15 % of its track under the wiper at half a turn, as its \
                 part P-A15 states and 50.0 Ω left at each end, as its part P-A15 states. \
                 Between its ends and its middle a track is taken to follow an exponential \
                 curve, which a real one does only nearly"
            ]
        );
        let theirs = report.table("response").unwrap().column("gain").unwrap()[0];
        assert!((theirs - ours).abs() < 0.01, "{turn}: {theirs} {ours}");
    }
}
