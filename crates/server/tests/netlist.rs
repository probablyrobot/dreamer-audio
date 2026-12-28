//! The netlists made from the reference circuits behave as the netlists
//! those circuits were written from (`fixtures/spice/`): ngspice finds
//! the same operating point.
//!
//! Needs ngspice. Without one the tests are skipped with a note, except
//! under `DAUDIO_SIM_TESTS=required`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_core::netlist::{Options, netlist};

fn fixtures() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures"))
}

/// Whether there is an ngspice to run.
fn ngspice() -> bool {
    let found = Command::new("ngspice").arg("--version").output().is_ok();
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice on this computer");
    }
    found
}

/// The operating point of a circuit: every node's voltage, by its name
/// in small letters. `circuit` is a netlist without analysis or `.end`.
fn operating_point(circuit: &str) -> BTreeMap<String, f64> {
    let directory = tempfile::tempdir().unwrap();
    let deck = directory.path().join("deck.cir");
    fs::write(
        &deck,
        format!("{circuit}.control\nset noaskquit\nop\nprint all\n.endc\n.end\n"),
    )
    .unwrap();
    // Its own home, so that nobody's `.spiceinit` is read.
    let output = Command::new("ngspice")
        .arg("-b")
        .arg(&deck)
        .current_dir(directory.path())
        .env("HOME", directory.path())
        .output()
        .unwrap();
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for trouble in [
        "singular matrix",
        "Error on line",
        "stepping failed",
        "Timestep too small",
    ] {
        assert!(!said.contains(trouble), "{said}");
    }
    let mut found = BTreeMap::new();
    for line in said.lines() {
        let Some((name, value)) = line.split_once(" = ") else {
            continue;
        };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        if name.contains('#') || name.contains(' ') {
            continue;
        }
        if let Ok(value) = value.parse::<f64>() {
            let name = name
                .strip_prefix("v(")
                .and_then(|name| name.strip_suffix(')'))
                .unwrap_or(&name)
                .to_owned();
            found.insert(name, value);
        }
    }
    assert!(!found.is_empty(), "no operating point in:\n{said}");
    found
}

/// Both netlists of a reference circuit, at rest: ours, and the one it
/// was written from with its test bench.
fn both(
    name: &str,
) -> (
    daudio_core::netlist::Netlist,
    BTreeMap<String, f64>,
    BTreeMap<String, f64>,
) {
    let circuit = Circuit::from_json(
        &fs::read_to_string(fixtures().join(format!("circuits/{name}.json"))).unwrap(),
    )
    .unwrap();
    let ours = netlist(&circuit, Library::generic(), Options::default()).unwrap();
    if let Some(directory) = std::env::var_os("DAUDIO_NETLISTS") {
        fs::write(
            Path::new(&directory).join(format!("{name}.cir")),
            &ours.text,
        )
        .unwrap();
    }
    let library = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/models/generic.lib");
    let theirs = format!(
        "* {name}, as written\n.include {library}\n.include {}\nVSIG in 0 DC 0 AC 1\n",
        fixtures().join(format!("spice/{name}.cir")).display()
    );
    let (ours_at, theirs_at) = (operating_point(&ours.text), operating_point(&theirs));
    (ours, ours_at, theirs_at)
}

/// Holds every net of the circuit to the voltage the reference netlist
/// gives the node of the same name, within `relative` of it and
/// `absolute` volts.
fn same_operating_point(name: &str, relative: f64, absolute: f64) {
    let (ours, ours_at, theirs_at) = both(name);
    let mut apart = Vec::new();
    for (node, net) in &ours.map.nodes {
        let ours = ours_at[node];
        match theirs_at.get(&net.to_ascii_lowercase()) {
            None => apart.push(format!("{net}: not in the fixture")),
            Some(theirs) if (ours - theirs).abs() > absolute + relative * theirs.abs() => {
                apart.push(format!("{net}: {ours} here, {theirs} in the fixture"));
            }
            Some(_) => {}
        }
    }
    assert!(apart.is_empty(), "{name}:\n{}", apart.join("\n"));
    assert!(ours.map.nodes.len() > 20);
}

#[test]
fn the_overdrive_rests_where_its_reference_netlist_does() {
    if ngspice() {
        // 0.1 % and 1 mV.
        same_operating_point("overdrive", 1e-3, 1e-3);
    }
}

#[test]
fn the_tube_amplifier_rests_where_its_reference_netlist_does() {
    if ngspice() {
        // 0.5 % and 10 mV: the transformer's windings are worked out from
        // its impedances here, and written by hand there.
        same_operating_point("tube-amp", 5e-3, 1e-2);
    }
}

#[test]
fn the_power_amplifier_rests_where_its_reference_netlist_does() {
    if ngspice() {
        // 0.5 % and 5 mV: a feedback amplifier's output sits millivolts
        // from zero, and its offset is what is left of large numbers.
        same_operating_point("power-amp", 5e-3, 5e-3);
    }
}

/// ngspice reads a node called `gnd` as node 0, whatever the deck means
/// by it. A circuit whose ground is `0v` and whose chassis is a net
/// called `gnd` had its chassis tied to the ground by that.
#[test]
fn a_net_called_gnd_that_is_not_the_ground_is_a_node_of_its_own() {
    let circuit = Circuit::from_json(
        r#"{
  "format": 1,
  "components": [
    {"ref": "R1", "kind": "resistor", "value": "10k", "pins": {"1": "vcc", "2": "gnd"}},
    {"ref": "R2", "kind": "resistor", "value": "10k", "pins": {"1": "gnd", "2": "0v"}},
    {"ref": "C1", "kind": "capacitor", "value": "100n", "pins": {"1": "vcc", "2": "0v"}}
  ],
  "nets": [
    {"name": "0v", "class": "ground"},
    {"name": "gnd", "class": "signal"},
    {"name": "vcc", "class": "supply"}
  ],
  "ports": [
    {"name": "9V", "kind": "supply", "net": "vcc", "voltage": "9"}
  ]
}"#,
    )
    .unwrap();
    let ours = netlist(&circuit, Library::generic(), Options::default()).unwrap();
    // The net keeps its name for whoever reads a result, and has a node
    // that ngspice takes for no other.
    let node = ours.map.node_of("gnd").unwrap().to_owned();
    assert_ne!(node.to_ascii_lowercase(), "gnd");
    assert_eq!(ours.map.net_of(&node), Some("gnd"));
    for line in ours.text.lines().filter(|line| !line.starts_with('*')) {
        assert!(
            !line
                .split_whitespace()
                .any(|word| word.eq_ignore_ascii_case("gnd")),
            "{line}"
        );
    }
    if !ngspice() {
        return;
    }
    // Half the supply, between two equal resistors: tied to the ground
    // it read 0 V.
    let at = operating_point(&ours.text);
    let chassis = at[&node.to_ascii_lowercase()];
    assert!((chassis - 4.5).abs() < 1e-6, "{at:?}");
}
