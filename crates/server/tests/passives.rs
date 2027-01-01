//! What a part's record states of a capacitor or an inductor besides
//! its value (its ESR, its leakage, its winding's resistance) is in the
//! circuit that ngspice runs and that the live engine plays, and only
//! where a record states it. The runs need ngspice and are skipped with
//! a note where there is none, except under `DAUDIO_SIM_TESTS=required`.

use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::analysis::Analysis;
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_core::netlist::{Options, netlist};
use daudio_core::parts::Part;
use daudio_server::sim::analyses::run_on;
use daudio_server::sim::report::Report;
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

/// A low-pass of 1 kΩ into 100 µF; 9 V through 1 MΩ onto a capacitor;
/// 9 V through 100 Ω onto an inductor. Each of the three has a part.
fn circuit() -> Circuit {
    Circuit::from_json(
        r#"{"format": 1, "name": "Passives", "components": [
          {"ref": "R1", "kind": "resistor", "value": "1k", "pins": {"1": "in", "2": "out"}},
          {"ref": "C1", "kind": "capacitor", "value": "100u", "part": "CAP-ESR", "pins": {"1": "out", "2": "gnd"}},
          {"ref": "R2", "kind": "resistor", "value": "1M", "pins": {"1": "vcc", "2": "n"}},
          {"ref": "C2", "kind": "capacitor", "value": "10u", "part": "CAP-LEAKY", "pins": {"1": "n", "2": "gnd"}},
          {"ref": "R3", "kind": "resistor", "value": "100", "pins": {"1": "vcc", "2": "m"}},
          {"ref": "L1", "kind": "inductor", "value": "5", "part": "CHOKE", "pins": {"1": "m", "2": "gnd"}}
        ], "nets": [{"name": "gnd", "class": "ground"}], "ports": [
          {"name": "in", "kind": "input", "net": "in", "source": {"kind": "ideal"}},
          {"name": "out", "kind": "output", "net": "out",
           "load": {"kind": "resistive", "resistance": "100M"}},
          {"name": "9V", "kind": "supply", "net": "vcc", "voltage": "9"}
        ]}"#,
    )
    .unwrap()
}

fn catalogue() -> Vec<Part> {
    vec![
        part("CAP-ESR", "capacitor", &[("esr", "1")]),
        // 50 V over 50 µA is a megohm.
        part(
            "CAP-LEAKY",
            "capacitor",
            &[("voltage", "50"), ("leakage", "50u")],
        ),
        part("CHOKE", "inductor", &[("dcr", "100")]),
        // Nothing of a resistor is written, whatever its record says.
        part("R-ODD", "resistor", &[("esr", "5"), ("dcr", "5")]),
    ]
}

#[test]
fn what_a_part_states_is_written_beside_the_value_and_nothing_where_it_states_none() {
    let circuit = circuit();
    let bare = netlist(&circuit, Library::generic(), Options::default()).unwrap();
    let with = Library::generic().clone().with_parts(&catalogue());
    let made = netlist(&circuit, &with, Options::default()).unwrap();
    let lines = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|line| {
                let line = line.to_ascii_lowercase();
                line.starts_with("c1 ")
                    || line.starts_with("c2 ")
                    || line.starts_with("l1 ")
                    || line.starts_with("r_c")
                    || line.starts_with("r_l")
            })
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(
        lines(&bare.text),
        ["C1 out 0 1e-4", "C2 n 0 1e-5", "L1 m 0 5e0"]
    );
    assert_eq!(
        lines(&made.text),
        [
            "R_C1_esr c1_esr 0 1e0",
            "C1 out c1_esr 1e-4",
            "C2 n 0 1e-5",
            "R_C2_leak n 0 1e6",
            "R_L1_dcr l1_dcr 0 1e2",
            "L1 m l1_dcr 5e0",
        ]
    );
    // An insulation resistance is taken as it is, before a leakage.
    let both = part(
        "X",
        "capacitor",
        &[("insulation", "30G"), ("voltage", "50"), ("leakage", "50u")],
    );
    assert_eq!(both.passive().unwrap().across, Some(30e9));
    assert!(
        part("Y", "capacitor", &[("leakage", "50u")])
            .passive()
            .is_none()
    );
    assert!(catalogue()[3].passive().is_none());
    assert_eq!(
        daudio_core::netlist::passives_said(&circuit, &with).unwrap(),
        "run with what their parts state besides a value: C1 with 1.00 Ω in series (its ESR), \
         as its part CAP-ESR states; C2 with 1.00 MΩ across it (its leakage), as its part \
         CAP-LEAKY states; L1 with 100 Ω in series (its winding), as its part CHOKE states. A \
         resistance is the same at every frequency and temperature here, which an ESR is not"
    );
    assert!(daudio_core::netlist::passives_said(&circuit, Library::generic()).is_none());
}

async fn run(runner: &Runner, library: &Library, settings: &str) -> Report {
    let analysis: Analysis = serde_json::from_str(settings).unwrap();
    run_on(
        runner,
        library,
        &daudio_server::sounds::Library::starter_only(),
        circuit(),
        Path::new(""),
        &ProjectPath::root(),
        &analysis,
    )
    .await
    .unwrap()
}

fn near(report: &Report, frequency: f64) -> f64 {
    let table = report.table("response").unwrap();
    let at = table.column("frequency").unwrap();
    let n = at
        .iter()
        .enumerate()
        .min_by(|a, b| {
            (a.1 / frequency)
                .ln()
                .abs()
                .total_cmp(&(b.1 / frequency).ln().abs())
        })
        .unwrap()
        .0;
    table.column("gain").unwrap()[n]
}

#[tokio::test]
async fn ngspice_and_the_live_engine_both_run_what_the_parts_state() {
    let with = Library::generic().clone().with_parts(&catalogue());
    let circuit = circuit();
    // The live engine: a megohm of leakage is there at rest, and an ohm
    // of ESR is what a 100 µF capacitor is at 10 kHz, where without it
    // the low-pass would be 16 dB further down.
    let rate = 48_000.0;
    let gain = |library: &Library| {
        let live = daudio_server::live::compile(&circuit, library, rate, None, None).unwrap();
        20.0 * daudio_server::live::response(&live.model, &[], &[10e3])[0].log10()
    };
    let (played, bare) = (gain(&with), gain(Library::generic()));
    assert!((played + 59.9).abs() < 0.3, "{played}");
    assert!((bare + 76.0).abs() < 0.5, "{bare}");
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    let rest = run(&runner, &with, r#"{"name": "op", "kind": "op"}"#).await;
    let volts =
        |report: &Report, net: &str| report.table("nets").unwrap().value(net, "voltage").unwrap();
    // Half of 9 V over a megohm of leakage, and over 100 Ω of winding.
    assert!((volts(&rest, "n") - 4.5).abs() < 0.01, "{}", rest.text());
    assert!((volts(&rest, "m") - 4.5).abs() < 0.01, "{}", rest.text());
    // The winding's heat and the leakage's are the parts', and the
    // inductor carries what goes through it, once.
    let parts = rest.table("components").unwrap();
    let column = |name: &str| {
        parts
            .columns
            .iter()
            .find(|column| column.name.contains(name))
            .unwrap_or_else(|| {
                panic!(
                    "{:?}",
                    parts.columns.iter().map(|c| &c.name).collect::<Vec<_>>()
                )
            })
    };
    let row = |reference: &str| parts.rows.iter().position(|row| row == reference).unwrap();
    let (power, current) = (column("power"), column("current"));
    assert!(
        (power.values[row("L1")] - 0.2025).abs() < 1e-3,
        "{}",
        rest.text()
    );
    assert!(
        (current.values[row("L1")] - 0.045).abs() < 1e-4,
        "{}",
        rest.text()
    );
    assert!(
        (power.values[row("C2")] - 20.25e-6).abs() < 1e-7,
        "{}",
        rest.text()
    );
    assert!(
        rest.notes
            .iter()
            .any(|note| note.contains("C1 with 1.00 Ω in series (its ESR)")),
        "{:?}",
        rest.notes
    );
    // Without what the parts state, the capacitor holds all 9 V and
    // the inductor is a wire.
    let ideal = run(
        &runner,
        Library::generic(),
        r#"{"name": "op", "kind": "op"}"#,
    )
    .await;
    assert!(volts(&ideal, "n") > 8.9 && volts(&ideal, "m").abs() < 1e-3);
    assert!(ideal.notes.iter().all(|note| !note.contains("ESR")));

    let settings = r#"{"name": "ac", "kind": "ac", "start": "100", "stop": "100k", "points": 20}"#;
    let theirs = near(&run(&runner, &with, settings).await, 10e3);
    assert!((theirs - played).abs() < 0.2, "{theirs} {played}");
    let theirs = near(&run(&runner, Library::generic(), settings).await, 10e3);
    assert!((theirs - bare).abs() < 0.3, "{theirs} {bare}");
}
