//! A transformer and a loudspeaker as the records of their parts state
//! them: the figures reach the netlist, so ngspice and the live engine
//! both have them, and a run says so. The runs need ngspice and are
//! skipped with a note where there is none, except under
//! `DAUDIO_SIM_TESTS=required`.

use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::analysis::Analysis;
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_core::netlist::{Options, load_impedance, netlist};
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

/// 2 kΩ into a transformer into a speaker. The figures are made up.
fn circuit(value: &str, load: &serde_json::Value) -> Circuit {
    let text = serde_json::json!({
        "format": 1, "name": "Output",
        "components": [
            {"ref": "T1", "kind": "transformer", "value": value, "part": "OT-TEST",
             "pins": {"p1": "drive", "p2": "gnd", "s1": "out", "s2": "gnd"}},
            {"ref": "R1", "kind": "resistor", "value": "2k", "pins": {"1": "in", "2": "drive"}},
        ],
        "nets": [{"name": "gnd", "class": "ground"}],
        "ports": [
            {"name": "in", "kind": "input", "net": "in",
    "source": {"kind": "ideal"}},
            {"name": "out", "kind": "output", "net": "out", "load": load},
        ],
    });
    Circuit::from_json(&text.to_string()).unwrap()
}

fn part(id: &str, kind: &str, params: &[(&str, &str)]) -> Part {
    Part {
        id: id.to_owned(),
        kind: kind.to_owned(),
        params: params
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        ..Part::default()
    }
}

fn library() -> Library {
    Library::generic().clone().with_parts(&[
        part(
            "OT-TEST",
            "transformer",
            &[
                ("primary_inductance", "20H"),
                ("primary_dcr", "300"),
                ("secondary_dcr", "0.5"),
                ("leakage_inductance", "20mH"),
            ],
        ),
        part(
            "SPK-TEST",
            "speaker",
            &[
                ("re", "6.2"),
                ("le", "0.9mH"),
                ("fs", "80Hz"),
                ("qms", "8"),
                ("qes", "0.8"),
            ],
        ),
    ])
}

fn played(circuit: &Circuit, library: &Library, hertz: &[f64]) -> Vec<f64> {
    let live = daudio_server::live::compile(circuit, library, 48_000.0, None, None).unwrap();
    daudio_server::live::response(&live.model, &[], hertz)
        .iter()
        .map(|gain| 20.0 * gain.log10())
        .collect()
}

const HERTZ: [f64; 4] = [30.0, 80.0, 1e3, 12e3];

#[test]
fn a_record_s_figures_are_the_ones_a_value_or_a_load_would_write() {
    let with = library();
    let named = serde_json::json!({"kind": "speaker", "resistance": "8", "part": "SPK-TEST"});
    // The speaker: at its resonance it is its voice coil and what the
    // cone adds there, 6.2 Ω and 6.2 Ω x 8 / 0.8, and nothing else but
    // the coil's inductance.
    let load = circuit("5k:8", &named).ports[1].load.clone().unwrap();
    let (real, imaginary) = load_impedance(&load, 80.0, &with).unwrap();
    assert!((real - 68.2).abs() < 1e-6, "{real}");
    assert!(
        (imaginary - std::f64::consts::TAU * 80.0 * 0.9e-3).abs() < 1e-6,
        "{imaginary}"
    );
    // A load that says its own goes before the record, figure by figure.
    let own = serde_json::json!({
        "kind": "speaker", "resistance": "8", "part": "SPK-TEST", "resonance": "100Hz",
    });
    let load = circuit("5k:8", &own).ports[1].load.clone().unwrap();
    let (real, _) = load_impedance(&load, 100.0, &with).unwrap();
    assert!((real - 68.2).abs() < 1e-6, "{real}");
    // A part nobody knows, and no part: the usual speaker, to the digit.
    let unknown = serde_json::json!({"kind": "speaker", "resistance": "8", "part": "NOBODY"});
    let plain = serde_json::json!({"kind": "speaker", "resistance": "8"});
    let text = |value: &str, load: &serde_json::Value, library: &Library| {
        netlist(&circuit(value, load), library, Options::default())
            .unwrap()
            .text
    };
    assert_eq!(text("5k:8", &unknown, &with), text("5k:8", &plain, &with));
    // The transformer: the record's figures are the ones its value
    // would write, and the value's own go first.
    let k = (1.0_f64 - 20e-3 / 20.0).sqrt();
    let written = format!("5k:8 20H rp=300 rs=0.5 k={k}");
    assert_eq!(
        text("5k:8", &plain, &with),
        text(&written, &plain, Library::generic())
    );
    assert_ne!(
        text("5k:8", &plain, &with),
        text("5k:8", &plain, Library::generic())
    );
    assert_eq!(
        text("5k:8 35H rp=250", &plain, &with),
        text(
            &format!(
                "5k:8 35H rp=250 rs=0.5 k={}",
                (1.0_f64 - 20e-3 / 35.0).sqrt()
            ),
            &plain,
            Library::generic()
        )
    );
}

#[tokio::test]
async fn a_transformer_and_a_speaker_of_the_catalogue_are_the_same_in_ngspice_and_live() {
    let with = library();
    let named = serde_json::json!({"kind": "speaker", "resistance": "8", "part": "SPK-TEST"});
    let plain = serde_json::json!({"kind": "speaker", "resistance": "8"});
    let as_stated = played(&circuit("5k:8", &named), &with, &HERTZ);
    let as_usual = played(&circuit("5k:8", &plain), Library::generic(), &HERTZ);
    // They are not the usual ones: at the bottom, where the primary's
    // inductance is what it is, and at the top, where the leakage and
    // the voice coil meet.
    assert!(
        (as_stated[0] - as_usual[0]).abs() > 1.0,
        "{as_stated:?} {as_usual:?}"
    );
    assert!(
        (as_stated[3] - as_usual[3]).abs() > 0.5,
        "{as_stated:?} {as_usual:?}"
    );
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    for (at, hertz) in HERTZ.iter().enumerate() {
        let analysis: Analysis = serde_json::from_value(serde_json::json!({
            "name": "ac", "kind": "ac", "start": format!("{hertz}"),
            "stop": format!("{}", hertz * 2.0), "points": 5,
        }))
        .unwrap();
        let report = run_on(
            &runner,
            &with,
            &daudio_server::sounds::Library::starter_only(),
            circuit("5k:8", &named),
            Path::new(""),
            &ProjectPath::root(),
            &analysis,
        )
        .await
        .unwrap();
        assert_eq!(
            report.notes,
            [
                "run as wound: T1 with a primary of 20.0 H, a primary winding of 300 Ω, a \
                 secondary winding of 500 mΩ, a leakage inductance of 20.0 mH, as its part \
                 OT-TEST states",
                "the load of out is the speaker SPK-TEST, with a voice coil of 6.20 Ω, 900 µH \
                 of inductance, a resonance at 80.0 Hz, a Q of 8 there, 62.0 Ω more at its peak \
                 as its record states; what the load says of itself goes first, and the rest is \
                 the usual speaker's",
            ]
        );
        let theirs = report.table("response").unwrap().column("gain").unwrap()[0];
        assert!(
            (theirs - as_stated[at]).abs() < 0.05,
            "{hertz}: {theirs} {as_stated:?}"
        );
    }
}
