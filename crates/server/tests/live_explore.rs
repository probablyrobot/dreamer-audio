//! Scratch: not kept.
use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_server::live;
use daudio_server::sim::{Ngspice, Runner};
use tempfile::TempDir;

fn circuit(path: &str) -> Circuit {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path),
    )
    .unwrap();
    Circuit::from_json(&text).unwrap()
}

#[tokio::test]
async fn explore() {
    let directory = TempDir::new().unwrap();
    let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
    for path in std::env::var("EXPLORE").unwrap_or_default().split(',') {
        if path.is_empty() {
            continue;
        }
        let circuit = circuit(path);
        for rate in [48_000.0] {
            let started = std::time::Instant::now();
            let out = match live::compile(&circuit, Library::generic(), rate, None, None) {
                Ok(out) => out,
                Err(said) => {
                    eprintln!("{path}: {said:?}");
                    continue;
                }
            };
            eprintln!(
                "{path}: {} states, {} devices in {:?}, over {} ({}), at rest {}, compiled in {:?}",
                out.model.states,
                out.model.devices.len(),
                out.model.blocks,
                out.model.over,
                out.advice,
                out.model.at_rest,
                started.elapsed()
            );
            for taken in &out.taken {
                if !matches!(taken.kind.as_str(), "resistor" | "capacitor" | "capacitor_polarized") {
                    eprintln!("  {} {}: {} -- {}", taken.reference, taken.kind, taken.is, taken.from);
                }
            }
            // How long a second takes, at each stepping.
            for over in [1, 2, 4, 8] {
                let Ok(out) = live::compile_stepping(&circuit, Library::generic(), rate, Some(over)) else { continue };
                let mut runtime = daudio_live::Runtime::new(out.model.clone());
                for level in if std::env::var_os("EXPLORE_LONG").is_some() { vec![0.01; 60] } else { vec![0.01, 0.1, 1.0] } {
                    let input: Vec<f64> = (0..48_000)
                        .map(|n| level * (std::f64::consts::TAU * 220.0 * n as f64 / rate).sin())
                        .collect();
                    let mut output = vec![0.0; input.len()];
                    let started = std::time::Instant::now();
                    runtime.process(&input, &mut output);
                    let took = started.elapsed().as_secs_f64();
                    let solved = runtime.solved();
                    let peak = output[24_000..].iter().fold(0.0_f64, |m, y| m.max(y.abs()));
                    eprintln!(
                        "    over {over} at {level} V: {:.1} times real time, {:.2} steps of the solver a step, worst {}, held {}, out {peak:.3} V peak",
                        1.0 / took,
                        solved.iterations as f64 / solved.steps.max(1) as f64,
                        solved.worst,
                        solved.held
                    );
                }
            }
            if std::env::var_os("EXPLORE_CHECK").is_none() { continue; }
            match live::check(
                &runner,
                Library::generic(),
                &daudio_server::sounds::Library::starter_only(),
                &circuit,
                Path::new(directory.path()),
                &ProjectPath::root(),
                rate,
            )
            .await
            {
                Ok(held) => {
                    for one in &held {
                        eprintln!(
                            "  {} at {}: {:.3} dB, {:.3} dB",
                            one.control, one.position, one.to_10k, one.to_20k
                        );
                    }
                }
                Err(said) => eprintln!("{path}: check: {said:?}"),
            }
        }
    }
}
