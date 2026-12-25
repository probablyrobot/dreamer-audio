//! The reference circuits in `fixtures/spice` stay consistent with the model
//! library beside them. Nothing here runs a simulator.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn spice() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/spice")
}

/// Logical lines: comments dropped, `+` continuations joined, lower case.
fn lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('*') {
            continue;
        }
        match line.strip_prefix('+') {
            Some(rest) if !out.is_empty() => {
                let last = out.last_mut().unwrap();
                last.push(' ');
                last.push_str(rest.trim());
            }
            _ => out.push(line.to_lowercase()),
        }
    }
    out
}

/// The models and subcircuits a library defines.
fn defined(library: &str) -> BTreeSet<String> {
    lines(library)
        .iter()
        .filter_map(|line| {
            let mut words = line.split(|c: char| c.is_whitespace() || c == '(');
            match words.next()? {
                ".model" | ".subckt" => words.next().map(str::to_owned),
                _ => None,
            }
        })
        .collect()
}

/// The model or subcircuit each device line names.
fn used(circuit: &str) -> BTreeSet<String> {
    lines(circuit)
        .iter()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            match line.chars().next()? {
                'q' => words.get(4),
                'd' => words.get(3),
                'x' => words.last(),
                _ => None,
            }
            .map(|word| (*word).to_owned())
        })
        .collect()
}

fn count(circuit: &str, kind: char) -> usize {
    lines(circuit)
        .iter()
        .filter(|line| line.starts_with(kind))
        .count()
}

#[test]
fn every_reference_circuit_uses_only_models_the_library_defines() {
    let library = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../core/models/generic.lib"
    ))
    .unwrap();
    let defined = defined(&library);
    for name in ["overdrive.cir", "tube-amp.cir", "power-amp.cir"] {
        let circuit = std::fs::read_to_string(spice().join(name)).unwrap();
        let used = used(&circuit);
        assert!(!used.is_empty(), "{name} uses no models");
        let missing: Vec<_> = used.difference(&defined).collect();
        assert!(missing.is_empty(), "{name} uses undefined {missing:?}");
        // A fixture is the circuit alone: the bench adds the rest.
        let lines = lines(&circuit);
        assert!(!lines.iter().any(|line| line.starts_with(".end")), "{name}");
        assert!(
            lines
                .iter()
                .any(|line| line.split_whitespace().any(|word| word == "in")),
            "{name} has no node `in`"
        );
    }
}

#[test]
fn the_reference_circuits_are_the_sizes_they_claim() {
    let read = |name: &str| std::fs::read_to_string(spice().join(name)).unwrap();
    let overdrive = read("overdrive.cir");
    assert_eq!((count(&overdrive, 'q'), count(&overdrive, 'x')), (2, 2));
    let tube = read("tube-amp.cir");
    assert_eq!(count(&tube, 'x'), 8);
    let power = read("power-amp.cir");
    assert_eq!(count(&power, 'q'), 55);
}
