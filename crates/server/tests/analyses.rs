//! Each analysis, run on the reference circuits. They need ngspice and
//! are skipped with a note where there is none, except under
//! `DAUDIO_SIM_TESTS=required`.

use std::fs;
use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::analysis::{Analysis, Kind};
use daudio_server::sim::analyses::run;
use daudio_server::sim::{Ngspice, Report, RunError, Runner};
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

/// A project directory holding one of the reference circuits.
struct Bench {
    directory: TempDir,
    runner: Runner,
    project: ProjectPath,
}

impl Bench {
    fn of(circuit: &str) -> Self {
        let directory = TempDir::new().unwrap();
        let fixture = format!(
            "{}/../../fixtures/circuits/{circuit}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        fs::copy(fixture, directory.path().join("circuit.json")).unwrap();
        let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
        Self {
            directory,
            runner,
            project: circuit.parse().unwrap(),
        }
    }

    fn path(&self) -> &Path {
        self.directory.path()
    }

    async fn run(&self, settings: &str) -> Result<Report, RunError> {
        let analysis: Analysis = serde_json::from_str(settings).unwrap();
        run(
            &self.runner,
            daudio_core::models::Library::generic(),
            self.path(),
            &self.project,
            &analysis,
        )
        .await
    }
}

/// The value of `column` where `of` is nearest to `at`.
fn near(report: &Report, table: &str, of: &str, at: f64, column: &str) -> f64 {
    let table = report
        .table(table)
        .unwrap_or_else(|| panic!("no table {table}"));
    let of = table.column(of).unwrap();
    let nearest = (0..of.len())
        .min_by(|a, b| (of[*a] - at).abs().total_cmp(&(of[*b] - at).abs()))
        .unwrap();
    table.column(column).unwrap()[nearest]
}

fn settings_error(result: Result<Report, RunError>) -> String {
    match result {
        Err(RunError::Settings(problems)) => problems.join("\n"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn the_operating_point_accounts_for_every_watt() {
    if !ngspice() {
        return;
    }
    for circuit in ["overdrive", "tube-amp", "power-amp"] {
        let report = Bench::of(circuit)
            .run(r#"{"name": "op", "kind": "op"}"#)
            .await
            .unwrap();
        assert_eq!(report.kind, Kind::Op);
        assert!(
            report.summary[0].starts_with("supplies: "),
            "{}",
            report.text()
        );
        // What the supplies give is what the parts turn to heat: nothing
        // is counted twice and nothing is left out, also of the parts
        // that are subcircuits.
        let sum = |table: &str| -> f64 {
            let powers = report.table(table).unwrap().column("power").unwrap();
            assert!(
                powers.iter().all(|watts| watts.is_finite()),
                "{circuit} {table}"
            );
            powers.iter().sum()
        };
        let (given, spent) = (sum("supplies"), sum("components"));
        assert!(
            (given - spent).abs() < 0.01 * given,
            "{circuit}: the supplies give {given} W and the parts dissipate {spent} W"
        );
        assert_eq!(report.notes, Vec::<String>::new(), "{circuit}");
    }

    let overdrive = Bench::of("overdrive");
    let report = overdrive
        .run(r#"{"name": "op", "kind": "op"}"#)
        .await
        .unwrap();
    let nets = report.table("nets").unwrap();
    assert!((nets.value("vref", "voltage").unwrap() - 4.49).abs() < 0.02);
    assert_eq!(nets.value("vcc", "voltage"), Some(9.0));
    let parts = report.table("components").unwrap();
    // An op-amp is a subcircuit: its dissipation is worked out at its pins.
    let opamp = parts.value("U1a", "power").unwrap();
    // (The generic op-amp model draws nothing from its supplies, so this
    // is next to nothing.)
    assert!((0.0..0.02).contains(&opamp), "{opamp}");
    // A resistor's is the current through it, squared, times its value.
    let (amperes, watts) = (
        parts.value("R1", "current").unwrap(),
        parts.value("R1", "power").unwrap(),
    );
    assert!(amperes.abs() > 1e-5 && watts > 0.0);
    assert!(
        report
            .summary
            .iter()
            .any(|line| line.starts_with("probes: clipped 4.49 V"))
    );
    assert!(
        report
            .summary
            .iter()
            .any(|line| line.starts_with("dissipation: "))
    );
    // The same again is read, not run.
    assert!(!report.cached);
    assert!(
        overdrive
            .run(r#"{"name": "op", "kind": "op"}"#)
            .await
            .unwrap()
            .cached
    );

    let report = Bench::of("tube-amp")
        .run(r#"{"name": "op", "kind": "op"}"#)
        .await
        .unwrap();
    let parts = report.table("components").unwrap();
    // A power tube: what its plate and screen dissipate, and its plate current.
    let (watts, plate) = (
        parts.value("V4", "power").unwrap(),
        parts.value("V4", "current").unwrap(),
    );
    assert!((15.0..22.0).contains(&watts), "{watts}");
    assert!((0.03..0.05).contains(&plate), "{plate}");
    let report = Bench::of("power-amp")
        .run(r#"{"name": "op", "kind": "op"}"#)
        .await
        .unwrap();
    let idle = report
        .table("probes")
        .unwrap()
        .value("idle", "current")
        .unwrap();
    assert!((idle - 0.038).abs() < 0.002, "{idle}");
}

#[tokio::test]
async fn the_frequency_response_gives_gain_corners_and_impedances() {
    if !ngspice() {
        return;
    }
    let report = Bench::of("power-amp")
        .run(r#"{"name": "ac", "kind": "ac"}"#)
        .await
        .unwrap();
    let text = report.text();
    assert!(
        text.contains("gain from in to spk: +26.8 dB at 1.00 kHz"),
        "{text}"
    );
    assert!(
        text.contains("from below 10.0 Hz to above 100 kHz"),
        "{text}"
    );
    assert!((near(&report, "response", "frequency", 1e3, "gain") - 26.8).abs() < 0.1);
    assert!(near(&report, "response", "frequency", 1e3, "phase").abs() < 2.0);
    // A power amplifier: tens of kilohms in, milliohms out, with the
    // speaker taken out of what was measured.
    let input = near(&report, "response", "frequency", 1e3, "input impedance");
    let output = near(&report, "response", "frequency", 1e3, "output impedance");
    assert!((15e3..25e3).contains(&input), "{input}");
    assert!((0.001..0.05).contains(&output), "{output}");
    assert_eq!(
        report
            .table("response")
            .unwrap()
            .column("frequency")
            .unwrap()
            .len(),
        81
    );

    // A band-pass: the corners are found.
    let overdrive = Bench::of("overdrive");
    let report = overdrive
        .run(r#"{"name": "ac", "kind": "ac"}"#)
        .await
        .unwrap();
    let table = report.table("response").unwrap();
    let band = daudio_dsp::response::band(
        table.column("frequency").unwrap(),
        table.column("gain").unwrap(),
        3.0,
    )
    .unwrap();
    assert!((band.peak - 27.6).abs() < 0.3, "{band:?}");
    assert!((280.0..330.0).contains(&band.low.unwrap()), "{band:?}");
    assert!((1.7e3..1.9e3).contains(&band.high.unwrap()), "{band:?}");
    assert!(
        report.text().contains("within 3 dB of that from 31"),
        "{}",
        report.text()
    );
    // Between two probes, over a band of one's own.
    let report = overdrive
        .run(
            r#"{"name": "tone", "kind": "ac", "reference": "clipped", "output": "out",
                "start": "100Hz", "stop": "10kHz", "points": 5}"#,
        )
        .await
        .unwrap();
    assert!(
        report.summary[0].starts_with("gain from clipped to out: "),
        "{}",
        report.text()
    );
    assert_eq!(
        report
            .table("response")
            .unwrap()
            .column("gain")
            .unwrap()
            .len(),
        11
    );
}

#[tokio::test]
async fn a_sine_through_the_circuit_gives_its_distortion() {
    if !ngspice() {
        return;
    }
    // A hi-fi amplifier: the gain of its response, and next to no distortion.
    let report = Bench::of("power-amp")
        .run(r#"{"name": "tran", "kind": "tran"}"#)
        .await
        .unwrap();
    let harmonics = report.table("harmonics").unwrap();
    assert_eq!(
        harmonics.rows,
        ["1", "2", "3", "4", "5", "6", "7", "8", "9"]
    );
    let fundamental = harmonics.value("1", "amplitude").unwrap();
    assert!((fundamental - 2.13).abs() < 0.02, "{fundamental}");
    assert!(
        harmonics.value("3", "level").unwrap() < -90.0,
        "{}",
        report.text()
    );
    assert!(
        report.text().contains("+26.8 dB from 96.9 mV peak at in"),
        "{}",
        report.text()
    );
    let waves = report.table("waveforms").unwrap();
    let time = waves.column("time").unwrap();
    assert_eq!(time.len(), 1921);
    assert!((time[1920] - 0.02).abs() < 1e-9);
    assert_eq!(
        waves
            .columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["time", "in", "spk", "vas", "bias", "idle"]
    );

    // A pedal that clips with two diodes back to back: mostly odd harmonics.
    let report = Bench::of("overdrive")
        .run(r#"{"name": "tran", "kind": "tran"}"#)
        .await
        .unwrap();
    let harmonics = report.table("harmonics").unwrap();
    let (second, third) = (
        harmonics.value("2", "level").unwrap(),
        harmonics.value("3", "level").unwrap(),
    );
    assert!((-25.0..-15.0).contains(&third), "{}", report.text());
    assert!(second < third - 20.0, "{}", report.text());
    assert!(
        report
            .summary
            .iter()
            .any(|line| line.starts_with("distortion: THD 10."))
    );
    assert!(
        report
            .summary
            .iter()
            .any(|line| line == "measured over the last 10.0 ms (10 cycles)")
    );
}

#[tokio::test]
async fn two_tones_a_step_a_burst_and_a_clip_go_in() {
    if !ngspice() {
        return;
    }
    let amp = Bench::of("power-amp");
    let report = amp
        .run(
            r#"{"name": "imd", "kind": "tran", "rate": "192kHz", "time": "10ms",
                "signal": {"kind": "two_tone", "frequencies": ["19kHz", "20kHz"], "amplitude": "50mV"}}"#,
        )
        .await
        .unwrap();
    let products = report.table("intermodulation").unwrap();
    assert_eq!(products.rows, ["f2-f1", "f1+f2", "2f1-f2", "2f2-f1"]);
    assert_eq!(
        products.column("frequency").unwrap(),
        [1e3, 39e3, 18e3, 21e3]
    );
    assert!(
        products
            .column("level")
            .unwrap()
            .iter()
            .all(|level| *level < -60.0),
        "{}",
        report.text()
    );
    assert!(
        report.text().contains("at 19.0 kHz and 20.0 kHz: "),
        "{}",
        report.text()
    );

    // Behind its output capacitor, a step comes back to rest.
    let report = Bench::of("overdrive")
        .run(
            r#"{"name": "step", "kind": "tran", "time": "50ms",
                "signal": {"kind": "step", "from": 0, "to": "10mV"}}"#,
        )
        .await
        .unwrap();
    let text = report.text();
    assert!(text.contains("out rests at"), "{text}");
    assert!(text.contains("after the step), and ends at"), "{text}");
    assert!(text.contains("out comes back to where it rests"), "{text}");

    let report = Bench::of("overdrive")
        .run(
            r#"{"name": "burst", "kind": "tran",
                "signal": {"kind": "burst", "frequency": "1kHz", "amplitude": "100mV", "cycles": 10}}"#,
        )
        .await
        .unwrap();
    let text = report.text();
    assert!(text.contains("during the burst out goes from"), "{text}");
    // Three times the burst, if the time is not said.
    assert_eq!(
        report
            .table("waveforms")
            .unwrap()
            .column("time")
            .unwrap()
            .len(),
        2881
    );

    // A clip: a twentieth of a second of 440 Hz at a tenth of full scale.
    let bench = Bench::of("overdrive");
    fs::create_dir(bench.path().join("audio")).unwrap();
    let samples: Vec<u8> = (0..2400)
        .flat_map(|n| {
            let sample = 0.1 * (std::f64::consts::TAU * 440.0 * f64::from(n) / 48_000.0).sin();
            ((sample * 32_767.0) as i16).to_le_bytes()
        })
        .collect();
    let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    wav.extend(48_000u32.to_le_bytes());
    wav.extend(96_000u32.to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend((samples.len() as u32).to_le_bytes());
    wav.extend(samples);
    fs::write(bench.path().join("audio/riff.wav"), wav).unwrap();
    let report = bench
        .run(r#"{"name": "riff", "kind": "tran", "signal": {"kind": "clip", "file": "riff.wav"}}"#)
        .await
        .unwrap();
    let text = report.text();
    assert!(text.contains("out is +"), "{text}");
    let waves = report.table("waveforms").unwrap();
    assert_eq!(waves.column("time").unwrap().len(), 4801);
    let peak = waves
        .column("in")
        .unwrap()
        .iter()
        .copied()
        .fold(0.0, f64::max);
    assert!((0.09..0.12).contains(&peak), "{peak}");
    assert_eq!(
        settings_error(
            bench
                .run(
                    r#"{"name": "x", "kind": "tran", "signal": {"kind": "clip", "file": "no.wav"}}"#
                )
                .await
        )
        .split(": ")
        .next()
        .unwrap(),
        "the clip `audio/no.wav` cannot be read"
    );
}

#[tokio::test]
async fn a_sweep_of_a_supply_and_a_transfer_curve() {
    if !ngspice() {
        return;
    }
    // Half the supply, whatever the supply.
    let overdrive = Bench::of("overdrive");
    let report = overdrive
        .run(r#"{"name": "sag", "kind": "dc", "source": "9V", "output": "vref", "points": 10}"#)
        .await
        .unwrap();
    let sweep = report.table("sweep").unwrap();
    let supply = sweep.column("9V").unwrap();
    assert_eq!((supply[0], supply.len()), (0.0, 10));
    assert!((supply[9] - 9.0).abs() < 1e-9);
    assert!((sweep.column("vref").unwrap()[9] - 4.49).abs() < 0.02);
    assert!(
        report.summary[0].starts_with("vref goes from 0 V to 4.49 V as 9V goes from 0 V to 9.00 V"),
        "{}",
        report.text()
    );
    // Through a capacitor a steady voltage does not pass, and the answer
    // says what to ask for.
    let report = overdrive
        .run(r#"{"name": "dc", "kind": "dc"}"#)
        .await
        .unwrap();
    assert!(
        report.summary[1].starts_with("out does not move: "),
        "{}",
        report.text()
    );

    // A hi-fi amplifier follows its input all the way.
    let report = Bench::of("power-amp")
        .run(r#"{"name": "transfer", "kind": "transfer"}"#)
        .await
        .unwrap();
    let text = report.text();
    assert!(
        text.contains("moves 22.0 V for a volt (+26.8 dB)"),
        "{text}"
    );
    assert!(
        text.contains("in a straight line, within a tenth, over the whole swing"),
        "{text}"
    );
    let curve = report.table("curve").unwrap();
    assert_eq!(curve.column("in").unwrap().len(), 1000);
    // A pedal driven softly, in the middle of its band, shows where its
    // diodes take over.
    let report = overdrive
        .run(
            r#"{"name": "knee", "kind": "transfer", "controls": {"RV2": 0.5},
                "signal": {"kind": "sine", "frequency": "800Hz", "amplitude": "200mV"}}"#,
        )
        .await
        .unwrap();
    let text = report.text();
    assert!(text.contains("out swings from"), "{text}");
}

#[tokio::test]
async fn noise_is_given_at_the_output_and_at_the_input() {
    if !ngspice() {
        return;
    }
    let report = Bench::of("overdrive")
        .run(r#"{"name": "noise", "kind": "noise"}"#)
        .await
        .unwrap();
    let text = report.text();
    assert!(
        text.contains("noise at out: 44.8 µV rms from 20.0 Hz to 20.0 kHz (-87.0 dBV)"),
        "{text}"
    );
    assert!(
        text.contains("referred to the input in: 39.6 µV rms"),
        "{text}"
    );
    let table = report.table("noise").unwrap();
    let (out, input) = (
        table.column("output density").unwrap(),
        table.column("input density").unwrap(),
    );
    assert_eq!(out.len(), table.column("frequency").unwrap().len());
    assert!(
        out.iter()
            .chain(input)
            .all(|density| *density > 0.0 && *density < 1e-5)
    );
    assert_eq!(
        settings_error(
            Bench::of("power-amp")
                .run(r#"{"name": "n", "kind": "noise", "output": "idle"}"#)
                .await
        ),
        "noise is measured as a voltage, and `idle` is a current"
    );
}

#[tokio::test]
async fn a_control_is_held_or_swept() {
    if !ngspice() {
        return;
    }
    let overdrive = Bench::of("overdrive");
    let report = overdrive
        .run(r#"{"name": "drive", "kind": "ac", "sweep": {"control": "RV1", "steps": 3}}"#)
        .await
        .unwrap();
    assert_eq!(report.summary.len(), 3, "{}", report.text());
    for (line, at) in report
        .summary
        .iter()
        .zip(["RV1 at 0: ", "RV1 at 0.5: ", "RV1 at 1: "])
    {
        assert!(line.starts_with(at), "{line}");
    }
    let gain = |at: &str| {
        near(
            &report,
            &format!("response with RV1 at {at}"),
            "frequency",
            1e3,
            "gain",
        )
    };
    assert!(
        gain("0") + 3.0 < gain("0.5") && gain("0.5") + 3.0 < gain("1"),
        "{}",
        report.text()
    );
    assert_eq!(report.tables.len(), 3);

    // Held for one analysis: the level control turned down.
    let usual = overdrive
        .run(r#"{"name": "ac", "kind": "ac"}"#)
        .await
        .unwrap();
    let quiet = overdrive
        .run(r#"{"name": "quiet", "kind": "ac", "controls": {"RV3": 0.1}}"#)
        .await
        .unwrap();
    assert!(
        near(&quiet, "response", "frequency", 1e3, "gain") + 10.0
            < near(&usual, "response", "frequency", 1e3, "gain")
    );

    // A switch goes through its positions.
    let report = Bench::of("booster")
        .run(r#"{"name": "bright", "kind": "ac", "sweep": {"control": "SW1"}}"#)
        .await
        .unwrap();
    assert!(
        report.summary[0].starts_with("SW1 at \"off\": "),
        "{}",
        report.text()
    );
    assert!(
        report.summary[1].starts_with("SW1 at \"on\": "),
        "{}",
        report.text()
    );

    assert_eq!(
        settings_error(
            overdrive
                .run(r#"{"name": "x", "kind": "op", "controls": {"R1": 0.5}}"#)
                .await
        ),
        "`R1` is not a potentiometer or a switch in this circuit (there are: RV1, RV2, RV3)"
    );
    assert_eq!(
        settings_error(
            overdrive
                .run(r#"{"name": "x", "kind": "op", "controls": {"RV1": "on"}}"#)
                .await
        ),
        "`RV1` is turned from 0 to 1; \"on\" is not a rotation"
    );
    assert_eq!(
        settings_error(
            Bench::of("booster")
                .run(
                    r#"{"name": "x", "kind": "op", "sweep": {"control": "SW1", "values": ["up"]}}"#
                )
                .await
        ),
        "`SW1` has the positions \"off\", \"on\"; \"up\" is not one"
    );
}

#[tokio::test]
async fn what_cannot_be_run_says_why() {
    // None of this needs ngspice: it is refused before a run.
    let bench = Bench::of("booster");
    assert_eq!(
        settings_error(
            bench
                .run(r#"{"name": "x", "kind": "ac", "output": "nowhere"}"#)
                .await
        ),
        "there is no output port, probe or net `nowhere` to measure (output ports: out; \
         probes: out, ic; or any net)"
    );
    assert_eq!(
        settings_error(
            bench
                .run(r#"{"name": "x", "kind": "op", "stop": "1kHz"}"#)
                .await
        ),
        "`stop` means nothing to an op analysis (operating point)"
    );
    assert_eq!(
        settings_error(
            bench
                .run(r#"{"name": "x", "kind": "ac", "start": "1kHz", "stop": "10Hz"}"#)
                .await
        ),
        "the sweep starts at 1.00 kHz and stops at 10.0 Hz; `stop` must be the higher"
    );
    assert_eq!(
        settings_error(
            bench
                .run(r#"{"name": "x", "kind": "dc", "source": "out"}"#)
                .await
        ),
        "there is no input or supply port `out` to sweep"
    );
    assert_eq!(
        settings_error(
            bench
                .run(r#"{"name": "x", "kind": "tran", "input": "aux"}"#)
                .await
        ),
        "there is no input port `aux` with a source"
    );

    // A part whose model is not there.
    let file = bench.path().join("circuit.json");
    let circuit = fs::read_to_string(&file).unwrap();
    assert!(circuit.contains("QN_SMALL"));
    fs::write(&file, circuit.replace("QN_SMALL", "BC549")).unwrap();
    let error = bench
        .run(r#"{"name": "op", "kind": "op"}"#)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "cannot_simulate");
    assert_eq!(
        error.to_string(),
        "the circuit cannot be simulated:\nQ1.model: the model BC549 of Q1 is not in the model library"
    );
}

#[test]
fn a_project_keeps_its_analyses_in_a_file() {
    use daudio_core::analysis::Analyses;
    use daudio_server::sim::analyses::{named, settings, write_settings};
    let directory = TempDir::new().unwrap();
    // Without the file there are the usual ones.
    assert_eq!(settings(directory.path()).unwrap(), Analyses::default());
    assert_eq!(named(directory.path(), "noise").unwrap().kind, Kind::Noise);
    let mut kept = Analyses::default();
    let wide: Analysis =
        serde_json::from_str(r#"{"name": "wide", "kind": "ac", "stop": "1MHz"}"#).unwrap();
    kept.set(wide.clone());
    write_settings(directory.path(), &kept).unwrap();
    assert_eq!(
        fs::read_to_string(directory.path().join("analysis.json")).unwrap(),
        "{\n  \"format\": 1,\n  \"analyses\": [\n    {\n      \"name\": \"wide\",\n      \
         \"kind\": \"ac\",\n      \"stop\": \"1MHz\"\n    }\n  ]\n}\n"
    );
    assert_eq!(named(directory.path(), "wide").unwrap(), wide);
    assert_eq!(
        named(directory.path(), "narrow").unwrap_err().to_string(),
        "there is no analysis `narrow`; there are: wide, op, ac, tran, dc, transfer, noise"
    );
    fs::write(directory.path().join("analysis.json"), "{").unwrap();
    assert!(
        settings(directory.path())
            .unwrap_err()
            .to_string()
            .starts_with("analysis.json cannot be read: ")
    );
}

#[tokio::test]
async fn distortion_against_level_and_against_frequency() {
    if !ngspice() {
        return;
    }
    // An overdrive distorts once it is driven hard enough.
    let overdrive = Bench::of("overdrive");
    let report = overdrive
        .run(
            r#"{"name": "thd-level", "kind": "tran",
                "sweep": {"control": "amplitude", "values": ["3m", "30m", 0.3]}}"#,
        )
        .await
        .unwrap();
    let table = report.table("distortion").unwrap();
    assert_eq!(table.rows, ["3m", "30m", "0.3"]);
    let names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "input",
            "frequency",
            "output",
            "thd",
            "even",
            "odd",
            "second",
            "third"
        ]
    );
    assert_eq!(table.column("input").unwrap(), [0.003, 0.03, 0.3]);
    assert_eq!(table.column("frequency").unwrap(), [1000.0; 3]);
    let thd = table.column("thd").unwrap();
    // Under a percent while its diodes are shut; several once they
    // conduct, and no more for more level: they clip a fixed 0.6 V
    // either way, on top of the signal the stage passes clean.
    assert!(thd[0] < 1.0 && thd[1] > 5.0 && thd[2] > 5.0, "{thd:?}");
    // Its diodes clip both ways alike: the odd harmonics lead.
    let (even, odd) = (table.column("even").unwrap(), table.column("odd").unwrap());
    assert!(odd[2] > 3.0 * even[2], "{even:?} {odd:?}");
    // Even and odd together are all of it.
    for row in 0..3 {
        assert!((even[row].hypot(odd[row]) - thd[row]).abs() < 1e-9);
    }
    // Each step is a run of its own, with its tables, and a line of the
    // summary.
    assert!(report.table("harmonics with amplitude at 30m").is_some());
    assert!(
        report.summary[2].starts_with("amplitude at 0.3: THD "),
        "{}",
        report.text()
    );
    // The row for 30 mV is what a run at 30 mV alone finds.
    let alone = overdrive
        .run(
            r#"{"name": "one", "kind": "tran",
                "signal": {"kind": "sine", "frequency": "1k", "amplitude": "30m"}}"#,
        )
        .await
        .unwrap();
    let levels = alone.table("harmonics").unwrap().column("level").unwrap();
    assert!((table.column("third").unwrap()[1] - levels[2]).abs() < 1e-9);

    // Against frequency: the same tone higher and lower. A low tone is
    // given the time its cycles need.
    let report = overdrive
        .run(
            r#"{"name": "thd-frequency", "kind": "tran",
                "signal": {"kind": "sine", "frequency": "1k", "amplitude": "100m"},
                "sweep": {"control": "frequency", "values": [100, "1k", "5k"]}}"#,
        )
        .await
        .unwrap();
    let table = report.table("distortion").unwrap();
    assert_eq!(table.column("frequency").unwrap(), [100.0, 1000.0, 5000.0]);
    assert_eq!(table.column("input").unwrap(), [0.1; 3]);
    let thd = table.column("thd").unwrap();
    assert!(
        thd.iter().all(|thd| thd.is_finite() && *thd > 0.1),
        "{thd:?}"
    );
    // The pedal's gain falls above its corner, so it clips less up there.
    assert!(thd[2] < thd[1], "{thd:?}");

    // What cannot be swept says why.
    let said = |settings: &'static str| {
        let overdrive = &overdrive;
        async move { overdrive.run(settings).await.unwrap_err().to_string() }
    };
    assert!(
        said(r#"{"name": "x", "kind": "tran", "sweep": {"control": "amplitude"}}"#)
            .await
            .contains("a sweep of `amplitude` needs its `values`"),
    );
    assert!(
        said(r#"{"name": "x", "kind": "ac", "sweep": {"control": "frequency", "values": [1]}}"#)
            .await
            .contains("`frequency` sweeps the sine of a `tran`; this is frequency response"),
    );
    assert!(
        said(
            r#"{"name": "x", "kind": "tran", "sweep": {"control": "amplitude", "values": ["loud"]}}"#
        )
        .await
        .contains("`loud` is not an amplitude to sweep to"),
    );
}
