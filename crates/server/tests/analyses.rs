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
            &daudio_server::sounds::Library::starter_only(),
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
        // The things a run at rest may say of these are which of their
        // parts it did not judge, and whose figures their transistors
        // have.
        let others: Vec<&String> = report
            .notes
            .iter()
            .filter(|note| {
                !note.contains("are judged, by rules that are ours")
                    && !note.starts_with("run with their ")
            })
            .collect();
        assert_eq!(others, Vec::<&String>::new(), "{circuit}");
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
async fn the_phase_at_a_mark_between_two_points_goes_the_short_way_round() {
    if !ngspice() {
        return;
    }
    // The overdrive turns its signal over, and near 13 Hz its phase goes
    // through half a turn: about -178° at one point of the sweep and
    // 176° at the next. Where exactly is read from a fine sweep.
    let bench = Bench::of("overdrive");
    let wide = bench
        .run(r#"{"name": "ac", "kind": "ac", "start": 5, "stop": 50, "points": 400}"#)
        .await
        .unwrap();
    let table = wide.table("response").unwrap();
    let (frequency, phase) = (
        table.column("frequency").unwrap(),
        table.column("phase").unwrap(),
    );
    let wraps = (1..frequency.len())
        .find(|n| phase[n - 1] < -90.0 && phase[*n] > 90.0)
        .expect("the overdrive's phase wraps");
    let turned = (phase[wraps - 1] + 180.0) / (phase[wraps - 1] + 360.0 - phase[wraps]);
    let half_turn = frequency[wraps - 1] * (frequency[wraps] / frequency[wraps - 1]).powf(turned);
    assert!((5.0..50.0).contains(&half_turn), "{half_turn}");
    // A band with that frequency at its middle, where the mark is put
    // when 1 kHz is outside, and the sweep's points (twenty in a decade
    // from its start) half a step to either side of it.
    let half_band = 10.0_f64.powf(16.5 / 20.0);
    let (start, stop) = (half_turn / half_band, half_turn * half_band);
    let report = bench
        .run(&format!(
            r#"{{"name": "ac", "kind": "ac", "start": {start}, "stop": {stop}}}"#
        ))
        .await
        .unwrap();
    let mark = half_turn;
    let table = report.table("response").unwrap();
    let frequency = table.column("frequency").unwrap();
    let phase = table.column("phase").unwrap();
    let after = frequency.partition_point(|f| *f <= mark);
    let (below, above) = (phase[after - 1], phase[after]);
    assert!(frequency[after - 1] < mark && mark < frequency[after]);
    assert!(
        below < -170.0 && above > 170.0,
        "the circuit's phase no longer wraps at the mark: {below} {above}"
    );
    // Between -178° and 176° the short way round is through 180°: a
    // straight line through the two numbers said about 0°.
    let text = report.text();
    let said = text
        .lines()
        .find_map(|line| line.split_once("(phase ")?.1.strip_suffix("°)"))
        .unwrap_or_else(|| panic!("{text}"));
    let said: f64 = said.parse().unwrap();
    assert!(said.abs() >= 176.0, "{text}");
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

/// Sound read back from a file a render wrote, in volts.
fn rendered(file: &str, full_scale: f64) -> (u32, Vec<f64>) {
    let sound = daudio_dsp::wav::read(&fs::read(file).unwrap()).unwrap();
    assert_eq!(sound.channels.len(), 1);
    let volts = sound.channels[0]
        .iter()
        .map(|sample| f64::from(*sample) * full_scale)
        .collect();
    (sound.rate, volts)
}

/// Puts a WAV in a bench's `audio/`.
fn clip(bench: &Bench, file: &str, rate: u32, samples: Vec<f64>) {
    use daudio_dsp::wav::{Format, Wav, write};
    let sound = Wav {
        rate,
        channels: vec![samples.into_iter().map(|sample| sample as f32).collect()],
    };
    fs::create_dir_all(bench.path().join("audio")).unwrap();
    fs::write(
        bench.path().join("audio").join(file),
        write(&sound, Format::Float32),
    )
    .unwrap();
}

#[tokio::test]
async fn a_sine_rendered_as_sound_distorts_as_the_transient_analysis_says() {
    use daudio_dsp::tone;
    if !ngspice() {
        return;
    }
    // The overdrive with a guitar's 100 mV at 1 kHz: a tenth of full
    // scale, full scale being a volt.
    let bench = Bench::of("overdrive");
    clip(
        &bench,
        "sine.wav",
        48_000,
        daudio_dsp::signal::sine(1000.0, 0.1, 48_000.0, 9601),
    );
    let report = bench
        .run(
            r#"{"name": "sound", "kind": "render",
                "signal": {"kind": "clip", "file": "sine.wav"}}"#,
        )
        .await
        .unwrap();
    assert_eq!(report.audio.len(), 1, "{}", report.text());
    let sound = &report.audio[0];
    assert_eq!(
        (sound.rate, sound.full_scale, sound.output_full_scale),
        (48_000, 1.0, 1.0)
    );
    assert!((sound.seconds - 0.2).abs() < 1e-9);
    let (rate, out) = rendered(&sound.output, sound.output_full_scale);
    assert_eq!((rate, out.len()), (48_000, 9601));
    let heard = tone::measure(&out, 48_000.0, 1000.0, 9).unwrap();

    // The same circuit and the same source in a transient analysis, at
    // the step the render was simulated with: four times 48 kHz.
    let analysed = bench
        .run(
            r#"{"name": "tran", "kind": "tran", "time": "200ms", "rate": "192k",
                "signal": {"kind": "sine", "frequency": "1k", "amplitude": "100m"}}"#,
        )
        .await
        .unwrap();
    let harmonics = analysed.table("harmonics").unwrap();
    let amplitude = |order: usize| harmonics.value(&order.to_string(), "amplitude").unwrap();
    let fundamental = amplitude(1);
    let thd = (2..=9).map(|n| amplitude(n).powi(2)).sum::<f64>().sqrt() / fundamental;
    assert!(thd > 0.05, "{thd}: the overdrive clips at this level");

    // The fundamental to a part in a thousand and the distortion to a
    // part in a hundred of itself. What differs is how the sine went in
    // (straight lines between 192 points a cycle, against the
    // simulator's own sine) and the filter that brings 192 kHz down to
    // 48 kHz, which leaves everything under 21 kHz as it was: the ninth
    // harmonic is at 9 kHz.
    let found = heard.harmonics.fundamental;
    assert!(
        (found / fundamental - 1.0).abs() < 1e-3,
        "{found} and {fundamental}"
    );
    let found = heard.harmonics.thd();
    assert!((found / thd - 1.0).abs() < 0.01, "{found} and {thd}");
    // Harmonic by harmonic, the ones that matter, to 0.2 dB. That is
    // how far the analysis itself is from where it settles: its seventh
    // harmonic is -37.30 dB stepped at 96 kHz, -37.16 dB at 192 kHz and
    // -37.11 dB from 768 kHz up. The render is stepped finer than its
    // 192 kHz, since ngspice stops at every sample of a source that
    // follows samples, and its sine is made of straight lines.
    for order in [3, 5, 7] {
        let level = harmonics.value(&order.to_string(), "level").unwrap();
        let found = heard.harmonics.level(order).unwrap();
        assert!((found - level).abs() < 0.2, "{order}: {found} and {level}");
    }

    // The clip as it went in is written too, at the same length.
    let (_, went_in) = rendered(&sound.input, sound.full_scale);
    assert_eq!(went_in.len(), 9601);
    let source = tone::measure(&went_in, 48_000.0, 1000.0, 5).unwrap();
    assert!((source.harmonics.fundamental - 0.1).abs() < 1e-5);
}

#[tokio::test]
async fn a_clip_renders_through_the_overdrive_and_the_tube_amplifier() {
    if !ngspice() {
        return;
    }
    // A second of single notes through the pedal. The amplifier's tubes
    // and transformer take a hundred times longer to simulate: a quarter
    // of a second, at twice the sound's rate.
    for (circuit, more, seconds, fast) in [
        ("overdrive", r#""time": "1""#, 1.0, "192 kHz"),
        (
            "tube-amp",
            r#""time": "0.25", "oversample": 2"#,
            0.25,
            "96.0 kHz",
        ),
    ] {
        let bench = Bench::of(circuit);
        let count = (seconds * 48_000.0) as usize + 1;
        assert_eq!(
            daudio_server::audio::add(bench.path(), "guitar").unwrap(),
            "guitar.wav"
        );
        let settings = format!(
            r#"{{"name": "riff", "kind": "render", {more},
                "signal": {{"kind": "clip", "file": "guitar.wav"}}}}"#
        );
        let settings = settings.as_str();
        let report = bench.run(settings).await.unwrap();
        let text = report.text();
        let sound = &report.audio[0];
        assert_eq!(sound.clip, "guitar.wav");
        assert_eq!(
            (sound.rate, sound.dry.as_ref(), sound.cabinet.as_ref()),
            (48_000, None, None)
        );
        let (_, out) = rendered(&sound.output, sound.output_full_scale);
        let (_, went_in) = rendered(&sound.input, sound.full_scale);
        assert_eq!((out.len(), went_in.len()), (count, count), "{circuit}");

        // What went in is the clip: at its own rate nothing is done to
        // it. It is in the project as whole numbers of 16 bits, so to
        // half of the least of those.
        let own = daudio_server::audio::shipped("guitar").unwrap();
        for (n, sample) in went_in.iter().enumerate().step_by(997) {
            let made = f64::from(own.channels[0][n]);
            assert!(
                (sample - made).abs() < 0.51 / 32768.0,
                "{n}: {sample} and {made}"
            );
        }
        // What came out is louder than what went in, and is no copy of it.
        let loud = |samples: &[f64]| daudio_dsp::level::level(samples).ac_rms;
        assert!(loud(&out) > 2.0 * loud(&went_in), "{circuit}: {text}");
        // The envelope: a row for each hundredth of a second.
        let envelope = report.table("envelope").unwrap();
        assert_eq!(envelope.column("time").unwrap().len(), count.div_ceil(480));
        assert_eq!(envelope.columns[1].name, "in");
        // The third column is the output, by its own name.
        let most = envelope.columns[2]
            .values
            .iter()
            .fold(0.0f64, |most, v| most.max(*v));
        let peak = out.iter().fold(0.0f64, |most, v| most.max(v.abs()));
        assert!((most - peak).abs() < 1e-6 * peak, "{most} and {peak}");
        let said = format!(
            "{} of `guitar.wav` at 48.0 kHz, simulated at {fast}",
            daudio_core::results::eng(seconds, "s")
        );
        assert!(text.contains(&said), "{text}");
        assert!(text.contains(&format!("sound: {}", sound.output)), "{text}");

        // Asked for again, nothing runs and the same files answer.
        assert!(!report.cached);
        let again = bench.run(settings).await.unwrap();
        assert!(again.cached);
        assert_eq!(again.audio, report.audio);

        // The amplifier, driven hard, puts well over a hundred volts on
        // its speaker at the peaks: its output tubes push a current, and
        // the speaker's impedance is many times its 8 ohms where it
        // resonates and where its coil's inductance rules. That is past
        // a full scale of one volt, which the answer says, and inside
        // one of a thousand.
        let passes = report
            .notes
            .iter()
            .any(|note| note.contains("passes full scale"));
        assert_eq!(passes, circuit == "tube-amp", "{circuit}: {text}");
        if circuit == "tube-amp" {
            let lower = bench
                .run(&format!(
                    r#"{{"name": "riff", "kind": "render", {more},
                        "output_full_scale": "1k",
                        "signal": {{"kind": "clip", "file": "guitar.wav"}}}}"#
                ))
                .await
                .unwrap();
            assert!(lower.cached, "the simulation is the same one");
            assert!(
                lower.notes.iter().all(|note| !note.contains("full scale")),
                "{}",
                lower.text()
            );
            let quiet = daudio_dsp::wav::read(&fs::read(&lower.audio[0].output).unwrap()).unwrap();
            let most = quiet.channels[0].iter().fold(0f32, |m, s| m.max(s.abs()));
            assert!(
                most < 1.0 && f64::from(most) > peak / 1000.0 * 0.999,
                "{most}"
            );
        }
    }
}

#[tokio::test]
async fn a_render_takes_a_source_a_volume_a_load_and_a_cabinet() {
    if !ngspice() {
        return;
    }
    let bench = Bench::of("overdrive");
    daudio_server::audio::add(bench.path(), "guitar").unwrap();
    let render = |more: &str| {
        format!(
            r#"{{"name": "riff", "kind": "render", "time": "0.5",
                "signal": {{"kind": "clip", "file": "guitar.wav"}}{more}}}"#
        )
    };
    let loud = |report: &Report| {
        let sound = &report.audio[0];
        daudio_dsp::level::level(&rendered(&sound.output, sound.output_full_scale).1).ac_rms
    };
    let plain = bench.run(&render("")).await.unwrap();

    // The volume turned down to a hundredth of its track: quieter.
    let low = bench
        .run(&render(r#", "volume": {"pot": "500k", "at": 0.01}"#))
        .await
        .unwrap();
    assert!(
        loud(&low) < loud(&plain) / 3.0,
        "{} and {}",
        loud(&low),
        loud(&plain)
    );
    // A volume control is a guitar's: a line source has none.
    let refused = settings_error(
        bench
            .run(&render(
                r#", "driver": {"kind": "line", "resistance": "600"},
                    "volume": {"pot": "500k", "at": 0.5}"#,
            ))
            .await,
    );
    assert!(refused.contains("is not a pickup"), "{refused}");
    // Another source and another load are another run.
    let line = bench
        .run(&render(
            r#", "driver": {"kind": "line", "resistance": "600"},
                "load": {"kind": "resistive", "resistance": "600"}"#,
        ))
        .await
        .unwrap();
    assert!(!line.cached);
    assert_ne!(line.audio[0].output, plain.audio[0].output);
    // The overdrive's output stage into 600 ohms is quieter than into
    // the megohm of the amplifier it expects.
    assert!(
        loud(&line) < loud(&plain),
        "{} and {}",
        loud(&line),
        loud(&plain)
    );

    // A cabinet that is one sample of a half, a millisecond late: what
    // comes out is the same sound, halved and a millisecond late, and
    // the circuit was not run again for it.
    let mut answer = vec![0.0; 100];
    answer[48] = 0.5;
    clip(&bench, "cab.wav", 48_000, answer);
    let through = bench
        .run(&render(r#", "cabinet": "cab.wav""#))
        .await
        .unwrap();
    assert!(through.cached);
    let sound = &through.audio[0];
    assert_eq!(sound.cabinet.as_deref(), Some("cab.wav"));
    assert_eq!(sound.dry.as_ref(), Some(&plain.audio[0].output));
    let (_, dry) = rendered(&plain.audio[0].output, 1.0);
    let (_, wet) = rendered(&sound.output, 1.0);
    assert_eq!(wet.len(), dry.len());
    for n in (48..wet.len()).step_by(101) {
        assert!((wet[n] - dry[n - 48] / 2.0).abs() < 1e-6, "{n}");
    }
    assert!(
        through.text().contains("it is outside the simulation"),
        "{}",
        through.text()
    );

    // What cannot be rendered says why.
    for (more, why) in [
        (
            r#", "cabinet": "none.wav""#,
            "the cabinet `audio/none.wav` cannot be read",
        ),
        (r#", "oversample": 3"#, "`oversample` is 1, 2, 4 or 8"),
        (r#", "rate": "1k""#, "sound is written at 8 kHz to 192 kHz"),
        (
            r#", "reference": "in""#,
            "`reference` means nothing to a render",
        ),
    ] {
        let said = settings_error(bench.run(&render(more)).await);
        assert!(said.contains(why), "{said}");
    }
    let said = settings_error(
        bench
            .run(
                r#"{"name": "riff", "kind": "render", "signal": {"kind": "sine",
                "frequency": "1k", "amplitude": "100m"}}"#,
            )
            .await,
    );
    assert!(said.contains("a render plays a sound"), "{said}");
    // Six seconds at eight times 96 kHz is more than a run gives.
    let said = settings_error(
        bench
            .run(
                r#"{"name": "riff", "kind": "render", "rate": "96k", "oversample": 8,
                "signal": {"kind": "clip", "file": "guitar.wav"}}"#,
            )
            .await,
    );
    assert!(
        said.contains("4.6 million points") && said.contains("that is 5.21 s of it"),
        "{said}"
    );
}

#[tokio::test]
async fn a_volume_control_divides_what_the_pickup_gives() {
    if !ngspice() {
        return;
    }
    // The overdrive from its pickup (6 kΩ and 2.5 H, with 500 pF of
    // cable), through a 500 kΩ volume control with a hundredth of its
    // track under the wiper.
    let bench = Bench::of("overdrive");
    let at_input = |report: &Report| -> f64 {
        let text = report.text();
        let after = text
            .split("the signal is ")
            .nth(1)
            .unwrap_or_else(|| panic!("{text}"));
        after.split(" dB").next().unwrap().parse().unwrap()
    };
    let full = bench.run(r#"{"name": "ac", "kind": "ac"}"#).await.unwrap();
    let low = bench
        .run(r#"{"name": "ac", "kind": "ac", "volume": {"pot": "500k", "at": 0.01}}"#)
        .await
        .unwrap();
    // At 1 kHz the pickup is 6 kΩ and 15.7 kΩ of reactance; above the
    // wiper are 495 kΩ; under it 5 kΩ beside the cable's 318 kΩ of
    // reactance and the pedal's own input, which the response gives as
    // 284 kΩ. The divider, as sizes:
    let omega = std::f64::consts::TAU * 1000.0;
    let (under, over) = (5e3, 495e3);
    let beside = 1.0 / (1.0 / under + 1.0 / 284e3);
    let cable = 1.0 / (omega * 500e-12);
    let below = beside * cable / (beside * beside + cable * cable).sqrt();
    let whole = ((6e3 + over + below).powi(2) + (omega * 2.5).powi(2)).sqrt();
    let expected = 20.0 * (below / whole).log10();
    assert!((expected + 40.3).abs() < 0.05, "{expected}");
    // To 0.2 dB: the pedal's input is taken as a resistance, which it is
    // not quite, and beside 5 kΩ its 284 kΩ moves the answer by 0.15 dB
    // at the very most; the report gives a tenth of a decibel.
    assert!((at_input(&low) - expected).abs() < 0.2, "{}", low.text());
    // Without the control the pickup is hardly loaded at all.
    assert!(at_input(&full).abs() < 0.5, "{}", full.text());
}

/// What two tones made together, from a report's table: the rows named
/// are added as powers.
fn products(report: &Report, rows: &[&str]) -> f64 {
    let table = report.table("intermodulation").unwrap();
    rows.iter()
        .map(|row| 10f64.powf(table.value(row, "level").unwrap() / 10.0))
        .sum::<f64>()
        .sqrt()
}

const SIDEBANDS: [&str; 6] = ["f2-f1", "f2+f1", "f2-2f1", "f2+2f1", "f2-3f1", "f2+3f1"];

#[tokio::test]
async fn the_smpte_pair_through_the_overdrive_gives_its_intermodulation() {
    use daudio_dsp::tone;
    if !ngspice() {
        return;
    }
    let bench = Bench::of("overdrive");
    // At a guitar's level the overdrive clips, and the 60 Hz tone turns
    // the 7 kHz one up and down with it.
    let report = bench
        .run(
            r#"{"name": "imd", "kind": "tran",
                "signal": {"kind": "generator", "wave": "smpte", "level": "100mV"}}"#,
        )
        .await
        .unwrap();
    let text = report.text();
    assert!(text.contains("intermodulation (SMPTE): "), "{text}");
    assert!(text.contains("at 60.0 Hz and 7.00 kHz: "), "{text}");
    let figure = products(&report, &SIDEBANDS);
    assert!(
        text.contains(&format!("intermodulation (SMPTE): {:.2} %", figure * 100.0)),
        "{figure}: {text}"
    );
    // A circuit that clips a tenth of a sine into harmonics does as much
    // to two tones: some percent, and neither nothing nor everything.
    assert!((0.02..0.2).contains(&figure), "{figure}");
    // It is the figure the measure gives for the output as it was
    // written down: the last 150 ms of 300 ms, three cycles of the
    // 20 Hz the two tones repeat at, at 96 kHz. The table holds
    // decibels to full precision, so they agree to rounding.
    let waves = report.table("waveforms").unwrap();
    let out = waves.column("out").unwrap();
    assert_eq!(out.len(), 28_801);
    let found = tone::two_tone(&out[out.len() - 14_400..], 96_000.0, 60.0, 7000.0, 4);
    assert!((found.smpte() / figure - 1.0).abs() < 1e-6, "{figure}");

    // A hundredth of that level is well under where the diodes come in:
    // the tones pass and make next to nothing together. What is left,
    // under a hundredth of a percent, is the simulator's own tolerance.
    let report = bench
        .run(
            r#"{"name": "imd", "kind": "tran",
                "signal": {"kind": "generator", "wave": "smpte", "level": "1mV"}}"#,
        )
        .await
        .unwrap();
    let small = products(&report, &SIDEBANDS);
    assert!(small < 2e-4, "{small}");

    // The other pair, 19 kHz and 20 kHz, by the tone at their
    // difference.
    let report = bench
        .run(
            r#"{"name": "imd", "kind": "tran",
                "signal": {"kind": "generator", "wave": "ccif", "level": "100mV"}}"#,
        )
        .await
        .unwrap();
    let text = report.text();
    assert!(text.contains("intermodulation (CCIF): "), "{text}");
    assert!(
        text.contains("the difference tone at 1.00 kHz, against the two tones added"),
        "{text}"
    );
    let table = report.table("intermodulation").unwrap();
    assert_eq!(table.value("f2-f1", "frequency"), Some(1000.0));
    assert_eq!(table.value("2f2-f1", "frequency"), Some(21_000.0));
    // At a rate that cannot follow 20 kHz it is refused, not run.
    let error = settings_error(
        bench
            .run(
                r#"{"name": "imd", "kind": "tran", "rate": "48k",
                    "signal": {"kind": "generator", "wave": "ccif"}}"#,
            )
            .await,
    );
    assert!(
        error.contains("give a `rate` of 80.0 kHz or more"),
        "{error}"
    );
}

#[tokio::test]
async fn the_same_generator_setting_gives_the_same_from_a_transient_run_and_a_render() {
    use daudio_dsp::tone;
    if !ngspice() {
        return;
    }
    let bench = Bench::of("overdrive");
    let signal = r#"{"kind": "generator", "wave": "smpte", "level": "100mV"}"#;
    // The render simulates at four times its 48 kHz; the transient run
    // is asked for the same 192 kHz, so both give the source the same
    // samples.
    let analysed = bench
        .run(&format!(
            r#"{{"name": "tran", "kind": "tran", "time": "300ms", "rate": "192k",
                "signal": {signal}}}"#
        ))
        .await
        .unwrap();
    let figure = products(&analysed, &SIDEBANDS);
    let report = bench
        .run(&format!(
            r#"{{"name": "sound", "kind": "render", "time": "300ms", "signal": {signal}}}"#
        ))
        .await
        .unwrap();
    let sound = &report.audio[0];
    assert_eq!(sound.clip, "smpte 100mV");
    assert_eq!((sound.rate, sound.full_scale), (48_000, 1.0));
    let (_, out) = rendered(&sound.output, sound.output_full_scale);
    assert_eq!(out.len(), 14_401);
    // 150 ms of both, three cycles of 20 Hz, ending 5 ms before the
    // end: the filter that brings the sound down to 48 kHz reaches 64
    // samples to either side, and past the end it finds nothing, so the
    // last millisecond of a file is not the circuit's.
    let heard = tone::two_tone(
        &out[out.len() - 7440..out.len() - 240],
        48_000.0,
        60.0,
        7000.0,
        4,
    );
    let waves = analysed.table("waveforms").unwrap();
    let traced = waves.column("out").unwrap();
    let seen = tone::two_tone(
        &traced[traced.len() - 29_760..traced.len() - 960],
        192_000.0,
        60.0,
        7000.0,
        4,
    );
    // Which is the figure the report gives over its own last 150 ms,
    // the circuit having settled: to a part in a thousand.
    assert!((seen.smpte() / figure - 1.0).abs() < 1e-3, "{figure}");
    // The two tones to two parts in a thousand, and what they made
    // together to a part in a hundred of itself: the simulation is the
    // same one, and between them is only the filter that brings 192 kHz
    // down to 48 kHz. It leaves everything under 21 kHz as it was to a
    // hundredth of a decibel, which is a part in 870: the 7 kHz tone
    // differs by 1.2 in a thousand, the 60 Hz one by less.
    for (heard, seen) in [(heard.low.0, seen.low.0), (heard.high.0, seen.high.0)] {
        assert!((heard / seen - 1.0).abs() < 2e-3, "{heard} and {seen}");
    }
    assert!(
        (heard.smpte() / seen.smpte() - 1.0).abs() < 0.01,
        "{} and {}",
        heard.smpte(),
        seen.smpte()
    );
    // What went in is written as the generator made it: 80 mV of 60 Hz
    // and 20 mV of 7 kHz, which add up to the 100 mV asked for.
    let (_, went_in) = rendered(&sound.input, sound.full_scale);
    let source = tone::two_tone(&went_in[went_in.len() - 7200..], 48_000.0, 60.0, 7000.0, 2);
    assert!((source.low.0 - 0.08).abs() < 1e-5 && (source.high.0 - 0.02).abs() < 1e-5);

    // A string for listening needs no clip: half a second of a plucked
    // low E.
    let report = bench
        .run(
            r#"{"name": "sound", "kind": "render", "time": "500ms",
                "signal": {"kind": "generator", "wave": "pluck", "note": "E2",
                           "level": "200mV"}}"#,
        )
        .await
        .unwrap();
    let sound = &report.audio[0];
    assert_eq!(sound.clip, "pluck E2 200mV");
    let (_, went_in) = rendered(&sound.input, sound.full_scale);
    assert_eq!(went_in.len(), 24_001);
    let most = went_in.iter().fold(0.0f64, |most, s| most.max(s.abs()));
    // The file's rate is a quarter of the one the string was made at,
    // and the pick's first burst reaches above what 48 kHz holds: its
    // largest sample is under the 200 mV, by a quarter as found.
    assert!((0.12..0.2).contains(&most), "{most}");
}

#[tokio::test]
async fn one_sweep_gives_the_response_and_the_distortion_steady_sines_give() {
    if !ngspice() {
        return;
    }
    let bench = Bench::of("overdrive");
    let report = bench
        .run(
            r#"{"name": "sweep", "kind": "tran",
                "signal": {"kind": "generator", "wave": "sweep", "level": "100mV"}}"#,
        )
        .await
        .unwrap();
    let text = report.text();
    assert!(
        text.contains("distortion from 78.7 Hz to 5.04 kHz"),
        "{text}"
    );
    // Against a sine held at each of three frequencies, at the same
    // level: the gain to 0.1 dB and the third harmonic, the overdrive's
    // largest, to 0.3 dB. The sweep is at each frequency only in
    // passing (a second for three decades), and a harmonic is cut out
    // of an answer that the next one runs into. At 1 kHz and 4 kHz the
    // third harmonics were found 0.01 dB and 0.02 dB apart.
    for frequency in ["250", "1k", "4k"] {
        let steady = bench
            .run(&format!(
                r#"{{"name": "sine", "kind": "tran", "time": "200ms", "rate": "384k",
                    "signal": {{"kind": "generator", "wave": "sine",
                                "frequency": "{frequency}", "level": "100mV"}}}}"#
            ))
            .await
            .unwrap();
        let hertz =
            daudio_core::circuit::parse_quantity(frequency, daudio_core::circuit::Unit::Hertz)
                .unwrap();
        let harmonics = steady.table("harmonics").unwrap();
        let third = harmonics.value("3", "level").unwrap();
        let found = near(&report, "distortion", "frequency", hertz, "third");
        assert!(
            (found - third).abs() < 0.3,
            "{frequency}: {found} and {third}"
        );
        let waves = steady.table("waveforms").unwrap();
        let (input, out) = (waves.column("in").unwrap(), waves.column("out").unwrap());
        let half = input.len() / 2;
        let size = |samples: &[f64]| {
            daudio_dsp::tone::component(&samples[half..half + 38_400], 384_000.0, hertz).0
        };
        let gain = daudio_dsp::decibels(size(out) / size(input));
        let found = near(&report, "response", "frequency", hertz, "gain");
        assert!(
            (found - gain).abs() < 0.1,
            "{frequency}: {found} and {gain}"
        );
        // And the fundamental that came out, in volts, to a hundredth.
        let found = near(&report, "distortion", "frequency", hertz, "output");
        assert!(
            (found / size(out) - 1.0).abs() < 0.01,
            "{frequency}: {found}"
        );
    }

    // Noise and a set of tones give the response too, more roughly; and
    // a waveform with nothing to measure at says how large it came out.
    let report = bench
        .run(
            r#"{"name": "noise", "kind": "tran",
                "signal": {"kind": "generator", "wave": "pink", "level": "1mVrms"}}"#,
        )
        .await
        .unwrap();
    // The overdrive at a level where it does not clip: +27.2 dB at
    // 1 kHz by a sine. Half a second of noise read over a third of an
    // octave holds some hundred independent parts of it there: within
    // 0.5 dB.
    let found = near(&report, "response", "frequency", 1000.0, "gain");
    assert!((found - 27.2).abs() < 0.5, "{found}");
    let report = bench
        .run(
            r#"{"name": "tones", "kind": "tran", "time": "100ms",
                "signal": {"kind": "generator", "wave": "multitone", "level": "1mV",
                           "tones": [{"frequency": "100"}, {"frequency": "1k"},
                                     {"frequency": "5k", "level": -6}]}}"#,
        )
        .await
        .unwrap();
    let found = near(&report, "tones", "frequency", 1000.0, "gain");
    assert!((found - 27.2).abs() < 0.1, "{found}");
    let report = bench
        .run(
            r#"{"name": "square", "kind": "tran",
                "signal": {"kind": "generator", "wave": "square", "frequency": "1k",
                           "level": "10mV", "duty": 0.25}}"#,
        )
        .await
        .unwrap();
    assert!(report.text().contains("out is +"), "{}", report.text());
    let error = settings_error(
        bench
            .run(
                r#"{"name": "bad", "kind": "tran",
                    "signal": {"kind": "generator", "wave": "square", "chord": "E"}}"#,
            )
            .await,
    );
    assert!(
        error.contains("`signal.chord` is not a setting of a `square`"),
        "{error}"
    );
}
