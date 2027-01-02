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

/// A transformer behind 1k, into 8 ohms.
fn driven(value: &str, part: Option<&str>) -> Circuit {
    let mut transformer = serde_json::json!({
        "ref": "T1", "kind": "transformer", "value": value,
        "pins": {"p1": "drive", "p2": "gnd", "s1": "out", "s2": "gnd"}});
    if let Some(part) = part {
        transformer["part"] = serde_json::json!(part);
    }
    let text = serde_json::json!({
        "format": 1, "name": "Core",
        "components": [
            transformer,
            {"ref": "R1", "kind": "resistor", "value": "1k", "pins": {"1": "in", "2": "drive"}},
        ],
        "nets": [{"name": "gnd", "class": "ground"}],
        "ports": [
            {"name": "in", "kind": "input", "net": "in", "source": {"kind": "ideal"}},
            {"name": "out", "kind": "output", "net": "out",
             "load": {"kind": "resistive", "resistance": "8"}},
        ],
    });
    Circuit::from_json(&text.to_string()).unwrap()
}

/// Where a core saturates is the value's, then the part's own flux,
/// then ours over the part's rating, and the netlist says which.
#[test]
fn where_a_core_saturates_is_the_values_then_the_parts_then_ours_over_its_rating() {
    let rated = Library::generic().clone().with_parts(&[
        part(
            "OT-RATED",
            "transformer",
            &[("rated_power", "15W"), ("rated_frequency", "30Hz")],
        ),
        part("OT-FLUX", "transformer", &[("saturation_flux", "0.9")]),
    ]);
    let lines = |value: &str, part: Option<&str>| -> Vec<String> {
        netlist(&driven(value, part), &rated, Options::default())
            .unwrap()
            .text
            .lines()
            .filter(|line| line.contains("flux") || line.starts_with("B_"))
            .map(str::to_owned)
            .collect()
    };
    // Nobody says: the transformer of before, with no core to bend.
    assert_eq!(lines("5k:8 20H", None), Vec::<String>::new());
    assert!(daudio_core::netlist::records_said(&driven("5k:8 20H", None), &rated).is_empty());

    // The value's: 1/(20 H * 0.5² V²s²) = 0.2 for the cube, and each
    // winding read through its resistance by its turns.
    let written = lines("5k:8 20H rp=100 rs=0.5 sat=0.5", None);
    assert_eq!(written.len(), 4, "{written:?}");
    assert!(
        written[0].starts_with("G_T1_flux1 0 t1_flux "),
        "{written:?}"
    );
    assert_eq!(written[2], "R_T1_flux t1_flux 0 1");
    assert_eq!(
        written[3],
        "B_T1_core drive 0 I=2e-1*V(t1_flux)*V(t1_flux)*V(t1_flux)"
    );
    let gain = |line: &str| line.rsplit(' ').next().unwrap().parse::<f64>().unwrap();
    // The primary: 20 H over its 100 ohms. The secondary: the root of
    // 20 H times its own 32 mH, over its half an ohm.
    assert!((gain(&written[0]) - 0.2).abs() < 1e-6, "{written:?}");
    assert!(
        (gain(&written[1]) - (20.0_f64 * 20.0 * 8.0 / 5e3).sqrt() / 0.5).abs() < 1e-4,
        "{written:?}"
    );
    let said = daudio_core::netlist::records_said(&driven("5k:8 sat=0.5", None), &rated);
    assert!(
        said[0].starts_with(
            "T1's core saturates: it takes twice the current its primary's inductance says at \
             500 mV·s across the whole primary, as its value states. How it bends there is ours"
        ),
        "{said:?}"
    );

    // The part's own flux.
    let said = daudio_core::netlist::records_said(&driven("5k:8", Some("OT-FLUX")), &rated);
    assert!(
        said[0].contains("at 900 mV·s across the whole primary, as its part OT-FLUX states"),
        "{said:?}"
    );
    // Its rating only: 15 W into 5k is 387 V at the crest, which at
    // 30 Hz is 2.05 V·s, and ours is one and a half times that. The
    // answer says whose the one and a half is.
    let said = daudio_core::netlist::records_said(&driven("5k:8", Some("OT-RATED")), &rated);
    assert!(
        said[0].contains(
            "at 3.08 V·s across the whole primary, which is 1.5 times, a figure of ours and not \
             the part's, the flux of the 15.0 W at 30.0 Hz its part OT-RATED is rated for into \
             5.00 kΩ"
        ),
        "{said:?}"
    );
    // The value's goes before the part's.
    let said = daudio_core::netlist::records_said(&driven("5k:8 sat=0.5", Some("OT-FLUX")), &rated);
    assert!(said[0].contains("as its value states"), "{said:?}");

    // A primary in halves about its centre tap, as the tube amplifier's
    // is: each half is read, with half the turns, and the core's
    // current goes from one end of the primary to the other.
    let root = format!("{}/../../fixtures", env!("CARGO_MANIFEST_DIR"));
    let mut amplifier: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}/circuits/tube-amp.json")).unwrap(),
    )
    .unwrap();
    let mut halves = 0;
    for component in amplifier["components"].as_array_mut().unwrap() {
        if component["kind"] == "transformer" && component["pins"]["pct"].is_string() {
            let value = format!("{} sat=2", component["value"].as_str().unwrap());
            component["value"] = serde_json::json!(value);
            halves += 1;
        }
    }
    assert_eq!(halves, 1);
    let amplifier = Circuit::from_json(&amplifier.to_string()).unwrap();
    let text = netlist(&amplifier, &rated, Options::default())
        .unwrap()
        .text;
    let written: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("_flux") || line.starts_with("B_"))
        .collect();
    eprintln!("{}", written.join("\n"));
    assert_eq!(written.len(), 5, "{written:?}");
    assert!(
        (gain(written[0]) - gain(written[1])).abs() < 1e-9,
        "{written:?}"
    );

    // A winding with no resistance gives no current to read.
    let refused = netlist(
        &driven("5k:8 rs=0 sat=0.5", None),
        &rated,
        Options::default(),
    )
    .unwrap_err();
    assert!(
        refused[0]
            .to_string()
            .contains("a winding of it is said to have no resistance"),
        "{refused:?}"
    );
}

/// A core that saturates bends a low note that is loud and leaves a
/// quiet one alone, holds a direct current's flux, and is the same in
/// ngspice and in the live engine.
#[tokio::test]
async fn a_core_that_saturates_is_the_same_in_ngspice_and_live() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    let library = Library::generic();
    let asked = || daudio_server::live::Asked {
        tone: Some(400.0),
        levels: Some([1.0, 20.0, 60.0]),
        ..Default::default()
    };
    let mut crests = Vec::new();
    for value in ["5k:8 20H rp=100 rs=0.5", "5k:8 20H rp=100 rs=0.5 sat=4m"] {
        let bent = daudio_server::live::bent_with(
            &runner,
            library,
            &daudio_server::sounds::Library::starter_only(),
            &driven(value, None),
            Path::new(""),
            &ProjectPath::root(),
            48_000.0,
            None,
            asked(),
        )
        .await
        .unwrap();
        for one in &bent {
            eprintln!(
                "{value} at {} V: out {:.4} V in ngspice, {:.4} V live; fundamental {:.3} dB, \
                 harmonics {:.3} dB, third {:.1} dB",
                one.level,
                one.out_ngspice,
                one.out_live,
                one.fundamental,
                one.harmonics,
                one.ngspice.get(1).copied().unwrap_or(f64::NAN),
            );
            assert!(one.meets, "{value}: {one:?}");
        }
        crests.push(bent);
    }
    let (plain, bends) = (&crests[0], &crests[1]);
    // Quiet, 1 V at 400 Hz is 0.4 mV·s: nothing of a 4 mV·s knee.
    assert!((bends[0].out_ngspice / plain[0].out_ngspice - 1.0).abs() < 1e-3);
    // Loud, 60 V would be 24 mV·s: the core takes current the source
    // must give through its 1k, and a third harmonic is there
    // that the plain transformer has none of.
    assert!(
        bends[2].out_ngspice < 0.97 * plain[2].out_ngspice,
        "{bends:?}"
    );
    assert!(bends[2].ngspice[1] > -40.0, "{:?}", bends[2].ngspice);
    assert!(plain[2].ngspice[1] < -100.0, "{:?}", plain[2].ngspice);
}

/// The flux a direct current puts in a core is in it: a single-ended
/// stage's standing current uses up the core before any signal does.
/// 10 V through 1k into a 20 H primary of 100 ohms gives 9.09 mA with a
/// core that never saturates; with a knee at 0.1 V·s the core takes
/// more, and the current that satisfies the winding, the core and the
/// resistor together is 9.512 mA.
#[tokio::test]
async fn a_direct_current_s_flux_is_in_the_core() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    let mut given = Vec::new();
    for value in ["5k:8 20H rp=100 rs=0.5", "5k:8 20H rp=100 rs=0.5 sat=0.1"] {
        let text = serde_json::json!({
            "format": 1, "name": "Standing",
            "components": [
                {"ref": "T1", "kind": "transformer", "value": value,
                 "pins": {"p1": "drive", "p2": "gnd", "s1": "out", "s2": "gnd"}},
                {"ref": "R1", "kind": "resistor", "value": "1k",
                 "pins": {"1": "vcc", "2": "drive"}},
            ],
            "nets": [{"name": "gnd", "class": "ground"}, {"name": "vcc", "class": "supply"}],
            "ports": [
                {"name": "10V", "kind": "supply", "net": "vcc", "voltage": "10"},
                {"name": "out", "kind": "output", "net": "out",
                 "load": {"kind": "resistive", "resistance": "8"}},
            ],
        });
        let analysis: Analysis =
            serde_json::from_value(serde_json::json!({"name": "op", "kind": "op"})).unwrap();
        let report = run_on(
            &runner,
            Library::generic(),
            &daudio_server::sounds::Library::starter_only(),
            Circuit::from_json(&text.to_string()).unwrap(),
            Path::new(""),
            &ProjectPath::root(),
            &analysis,
        )
        .await
        .unwrap();
        given.push(report.table("supplies").unwrap().column("current").unwrap()[0]);
    }
    assert!((given[0] - 10.0 / 1100.0).abs() < 1e-6, "{given:?}");
    assert!((given[1] - 9.512_419e-3).abs() < 1e-6, "{given:?}");
}
