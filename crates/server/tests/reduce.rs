//! Real parts in the live engine (`docs/live.md`, `docs/parts.md`): a
//! part's live figures read from its model or fitted to it, kept with
//! where they came from; a part with no model said to have none; and a
//! circuit played with its parts' values drawn within their tolerances.

mod common;

use std::path::Path;

use common::Bench;
use daudio_core::ProjectPath;
use daudio_core::circuit::Circuit;
use daudio_core::models::{Library, Trust};
use daudio_core::parts::{Part, seed};
use daudio_core::reduced::offered;
use daudio_server::client;
use daudio_server::models::{Import, prepare};
use daudio_server::sim::{Ngspice, Runner};
use daudio_server::{live, reduce, spread};
use serde_json::json;
use tempfile::TempDir;

const TODAY: &str = "2026-12-27";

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

fn runner(directory: &TempDir) -> Runner {
    Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {})
}

fn text(name: &str) -> String {
    let root = format!("{}/../../fixtures", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(format!("{root}/live/{name}.json"))
        .or_else(|_| std::fs::read_to_string(format!("{root}/circuits/{name}.json")))
        .unwrap()
}

fn fixture(name: &str) -> Circuit {
    Circuit::from_json(&text(name)).unwrap()
}

/// A circuit with something of each of some components changed.
fn with(name: &str, change: &dyn Fn(&mut serde_json::Value)) -> Circuit {
    let mut circuit: serde_json::Value = serde_json::from_str(&text(name)).unwrap();
    for component in circuit["components"].as_array_mut().unwrap() {
        change(component);
    }
    Circuit::from_json(&circuit.to_string()).unwrap()
}

/// Every diode, transistor and JFET of the reference circuits that has
/// a part chosen gets its live figures from that part's own model with
/// no hand work, and the record says where they came from.
#[test]
fn every_chosen_device_of_the_reference_circuits_has_live_figures_from_its_own_model() {
    let (library, catalogue) = (Library::generic(), seed());
    let mut found = 0;
    for name in [
        "overdrive",
        "booster",
        "tube-amp",
        "power-amp",
        "clipper",
        "fuzz",
    ] {
        for component in &fixture(name).components {
            let Some(device) = daudio_core::reduced::device_of(&component.kind) else {
                continue;
            };
            let Some(id) = &component.part else {
                continue;
            };
            // A part the seed has not is one somebody adds with the model
            // the circuit names for it (`daudio parts add`).
            let added = Part {
                id: id.clone(),
                kind: component.kind.clone(),
                model: component.model.clone().unwrap_or_default(),
                ..Part::default()
            };
            let part = catalogue
                .iter()
                .find(|part| part.id.eq_ignore_ascii_case(id))
                .unwrap_or(&added);
            // An op-amp's are not read from a model: they are what its
            // own record states, and it says how to have them.
            if device == "opamp" {
                let why = reduce::read(library, part, TODAY).unwrap_err();
                assert!(
                    why.ends_with(&format!(
                        "`daudio parts live {} --stated` does that",
                        part.id
                    )),
                    "{why}"
                );
                continue;
            }
            // A pentode that comes with the app is not written with
            // Koren's equations, whose figures a tube's record is: it
            // has none read, and is played as it is written.
            if device == "pentode" {
                let why = reduce::read(library, part, TODAY).unwrap_err();
                assert!(
                    why.contains("is not written with Koren's equations")
                        && why.ends_with("The live engine plays it as it is written all the same"),
                    "{why}"
                );
                assert!(
                    daudio_server::models::plays_live(library, &part.model, "pentode").is_ok(),
                    "{id}"
                );
                continue;
            }
            let (record, _) = reduce::read(library, part, TODAY)
                .unwrap_or_else(|why| panic!("{name} {}: {why}", component.reference));
            assert_eq!(record.problems(), Vec::<String>::new(), "{id}");
            assert_eq!(record.how, "read");
            // Its figures are of the model the offline run uses for it.
            assert_eq!(Some(&record.of), component.model.as_ref(), "{name} {id}");
            assert!(
                record.from().contains("crates/core/models/generic.lib"),
                "{id}"
            );
            assert!(record.from().contains("not from any maker's model"), "{id}");
            found += 1;
        }
    }
    assert!(found >= 8, "{found}");
    // What the tube amplifier's first valve is: the figures Koren's
    // equations are written with in its model, the capacitances between
    // its electrodes, and whose they are.
    let part = catalogue.iter().find(|part| part.id == "12AX7").unwrap();
    let (record, besides) = reduce::read(library, part, TODAY).unwrap();
    assert_eq!(
        (record.device.as_str(), record.of.as_str()),
        ("triode", "TRIODE_12AX7")
    );
    assert_eq!(
        record.figures(),
        "MU 100, EX 1.4, KG1 1060, KP 600, KVB 300, CGK 1.60 pF, CGP 1.70 pF, CPK 460 fF, RGI \
         2.00 kΩ"
    );
    assert_eq!(besides, Vec::<String>::new());
    // Written out again, it is the model it was read from, line for
    // line but for how a number is written.
    let again = record.card("TRIODE_12AX7");
    assert!(
        again.contains("Bg1 p k I=2*uramp(V(e1))**ex/kg1")
            && again.contains(".param mu=1e2 ex=1.4e0 kg1=1.06e3 kp=6e2 kvb=3e2")
            && again.contains("Dgi gi k D_GRID"),
        "{again}"
    );
    // What the overdrive's transistor is, figure for figure.
    let part = catalogue.iter().find(|part| part.id == "2N5088").unwrap();
    let (record, besides) = reduce::read(library, part, TODAY).unwrap();
    assert_eq!(record.of, "QN_SMALL");
    assert!(record.figures().starts_with("IS "), "{}", record.figures());
    assert!(record.figures().contains("BF 450"), "{}", record.figures());
    assert!(besides.contains(&"XTB".to_owned()), "{besides:?}");
    assert!(
        record.note.contains("Not taken of the card: "),
        "{}",
        record.note
    );
}

/// A part with no model says so; one whose kind the engine has no
/// equations for says that.
#[test]
fn a_part_with_no_model_says_so() {
    let library = Library::generic();
    let bare = Part {
        id: "1N-BARE".to_owned(),
        kind: "diode".to_owned(),
        ..Part::default()
    };
    let said = reduce::read(library, &bare, TODAY).unwrap_err();
    assert_eq!(
        said,
        "1N-BARE has no model: a component with it plays the model the circuit names for it, \
         and where that is none the usual one of its kind, D_SIGNAL, and is said to"
    );
    let gone = Part {
        model: "D_NOWHERE".to_owned(),
        ..bare.clone()
    };
    assert_eq!(
        reduce::read(library, &gone, TODAY).unwrap_err(),
        "the model of 1N-BARE, D_NOWHERE, is not in the library"
    );
    let pot = seed()
        .into_iter()
        .find(|part| part.id == "POT-16MM-A")
        .unwrap();
    assert!(
        reduce::read(library, &pot, TODAY)
            .unwrap_err()
            .contains("no device's equations for a potentiometer")
    );
    assert!(
        reduce::said(library, &bare)
            .join("\n")
            .contains("has no model")
    );
}

/// A device that names no model plays its part's, or the usual one of
/// its kind, and each is said where the part is used.
#[test]
fn a_device_with_no_model_falls_back_and_is_said_to() {
    let library = Library::generic();
    let mut catalogue = seed();
    catalogue.push(Part {
        id: "1N-BARE".to_owned(),
        kind: "diode".to_owned(),
        ..Part::default()
    });
    // D1 has a part with no model, D2 a part with one, and neither a
    // model of its own.
    let circuit = with("clipper", &|component| {
        if component["ref"] == "D1" {
            component["part"] = json!("1N-BARE");
            component.as_object_mut().unwrap().remove("model");
        }
        if component["ref"] == "D2" {
            component["part"] = json!("1N5817");
            component.as_object_mut().unwrap().remove("model");
        }
    });
    // As it is, there is no netlist of it.
    assert!(live::compile(&circuit, library, 48_000.0, None, None).is_err());
    let ready = live::ready(&circuit, library, &catalogue);
    let mut made = live::compile(&ready.circuit, &ready.playing, 48_000.0, None, None).unwrap();
    live::told(&mut made, &ready, &catalogue);
    let of = |reference: &str| {
        made.taken
            .iter()
            .find(|taken| taken.reference == reference)
            .unwrap()
    };
    assert!(of("D1").usual);
    assert!(
        of("D1").from.contains(
            "the part chosen, 1N-BARE, has no model, and the circuit names none: it plays the \
             usual one of its kind, D_SIGNAL, here and in ngspice, and not the part"
        ),
        "{}",
        of("D1").from
    );
    assert!(
        of("D2").from.contains(
            "the circuit names no model for it: it plays D_SCHOTTKY, the model of the part \
             chosen, 1N5817"
        ),
        "{}",
        of("D2").from
    );
    // And the two diodes are not the same in it.
    assert_ne!(of("D1").is, of("D2").is);
    // A resistor's part says its tolerance where it is used.
    let circuit = with("clipper", &|component| {
        if component["ref"] == "R1" {
            component["part"] = json!("R-MF-0.25W-1");
        }
        if component["ref"] == "RV1" {
            component["part"] = json!("POT-16MM-A");
        }
    });
    let ready = live::ready(&circuit, library, &catalogue);
    let mut made = live::compile(&ready.circuit, &ready.playing, 48_000.0, None, None).unwrap();
    live::told(&mut made, &ready, &catalogue);
    let said = |reference: &str| {
        made.taken
            .iter()
            .find(|taken| taken.reference == reference)
            .unwrap()
            .from
            .clone()
    };
    assert!(
        said("R1").contains("R-MF-0.25W-1 states tolerance 1%"),
        "{}",
        said("R1")
    );
    assert!(
        said("RV1").contains("POT-16MM-A states tolerance 20% and taper A"),
        "{}",
        said("RV1")
    );
    assert!(
        said("D1").contains("no record of where these figures came from is kept with 1N914"),
        "{}",
        said("D1")
    );
}

/// Somebody else's figures name their source, its commit and its terms,
/// and become a model like any import.
#[test]
fn what_is_offered_names_its_source_and_its_terms() {
    let catalogue = seed();
    let diode = catalogue.iter().find(|part| part.id == "1N4148").unwrap();
    let (import, record) = reduce::taking(diode, "livespice").unwrap();
    assert_eq!(record.of, "1N4148_LIVESPICE");
    assert_eq!(
        import.text,
        ".model 1N4148_LIVESPICE D(IS=2.52e-09 N=1.752)\n"
    );
    assert_eq!(import.license, "MIT");
    assert!(
        import
            .source
            .contains("https://github.com/dsharlet/LiveSPICE")
    );
    assert!(import.source.contains("Copyright (c) 2013 Dillon Sharlet"));
    assert!(import.source.contains("b2a4bb0ec4d3"));
    assert_eq!(
        (record.how.as_str(), record.license.as_str()),
        ("read", "MIT")
    );
    assert!(
        reduce::taking(diode, "germaniumbjts")
            .unwrap_err()
            .contains("germaniumbjts has no figures for 1N4148")
    );
    assert!(
        reduce::taking(diode, "somewhere")
            .unwrap_err()
            .contains("is not a source that comes with the app: livespice, germaniumbjts")
    );
    // The measured germanium transistors, for a part somebody adds.
    let ac128 = Part {
        id: "AC128".to_owned(),
        kind: "pnp".to_owned(),
        ..Part::default()
    };
    let (import, record) = reduce::taking(&ac128, "germaniumbjts").unwrap();
    assert_eq!(import.trust, Trust::Measured);
    assert_eq!(record.how, "measured");
    assert!(
        import
            .text
            .starts_with(".model AC128_GERMANIUMBJTS PNP(BF=229.6 BR=14.66 ")
    );
    assert!(record.note.contains("Holmes") && record.note.contains("Not taken of it: VT="));
    let (origins, records, left) = offered();
    assert_eq!(origins.len(), 2);
    assert!(records.len() > 40 && left.len() > 10);
}

/// Through the backend: figures are read and kept once, taken figures
/// become the part's model for ngspice and live alike, and forgetting
/// takes only the record.
#[tokio::test]
async fn live_figures_are_kept_taken_and_forgotten_through_the_backend() {
    let bench = Bench::empty();
    let server = bench.start().await;
    let info = server.info().clone();
    let ask = |body: serde_json::Value| {
        let info = info.clone();
        async move { client::post(&info, "/api/parts/live", &body).await }
    };
    let kept = ask(json!({ "id": "1N914", "op": "model" })).await.unwrap();
    assert_eq!(kept["changed"], true);
    assert_eq!(kept["part"]["live"]["of"], "D_SIGNAL");
    assert_eq!(kept["part"]["live"]["how"], "read");
    assert_eq!(kept["part"]["live"]["params"]["is"], "2.5e-9");
    let again = ask(json!({ "id": "1N914", "op": "model" })).await.unwrap();
    assert_eq!(again["changed"], false);
    // What cannot be: no such part, a kind with no device, figures with
    // no source.
    for (body, why) in [
        (
            json!({ "id": "NOPE", "op": "model" }),
            "there is no part with the id NOPE",
        ),
        (
            json!({ "id": "TL072", "op": "model" }),
            "`daudio parts live TL072 --stated` does that",
        ),
        (
            json!({ "id": "POT-16MM-A", "op": "model" }),
            "no device's equations for a potentiometer",
        ),
        (
            json!({ "id": "1N914", "op": "stated" }),
            "figures a record states are made a model for an op-amp, and 1N914 is a diode",
        ),
        (
            json!({ "id": "1N914", "op": "given", "record": {
                "device": "d", "how": "typed", "params": { "is": "1e-9" },
                "source": "", "license": "none stated", "day": TODAY } }),
            "where the figures came from is not said",
        ),
        (
            json!({ "id": "1N914", "op": "given", "record": {
                "device": "d", "how": "read", "params": { "is": "1e-9" },
                "source": "x", "license": "none stated", "day": TODAY } }),
            "were `typed` or `measured`",
        ),
        (json!({ "id": "1N914", "op": "guess" }), "does not read"),
    ] {
        let refused = ask(body.clone()).await.unwrap_err().to_string();
        assert!(refused.contains(why), "{body}: {refused}");
    }
    let forgotten = ask(json!({ "id": "1N914", "op": "forget" })).await.unwrap();
    assert_eq!(forgotten["changed"], true);
    assert!(forgotten["part"].get("live").is_none());
    assert_eq!(forgotten["part"]["model"], "D_SIGNAL");
    if !ngspice() {
        return;
    }
    // Taking runs the card in a diode's test circuit, as any import.
    let taken = ask(json!({ "id": "1N914", "op": "take", "from": "livespice" }))
        .await
        .unwrap();
    assert_eq!(taken["part"]["model"], "1N914_LIVESPICE");
    assert_eq!(taken["part"]["live"]["license"], "MIT");
    assert!(
        taken["checks"][0]
            .as_str()
            .unwrap()
            .starts_with("1N914_LIVESPICE as diode: "),
        "{taken}"
    );
    let models = client::get(&info, "/api/models").await.unwrap().to_string();
    assert!(models.contains("1N914_LIVESPICE") && models.contains("dsharlet/LiveSPICE"));
    let given = ask(json!({ "id": "1N5817", "op": "given", "record": {
        "device": "d", "how": "measured", "params": { "is": "3e-6", "n": "1.05" },
        "source": "ten parts on the bench", "license": "none stated", "day": "2000-01-01" } }))
    .await
    .unwrap();
    assert_eq!(given["part"]["model"], "1N5817_LIVE");
    assert_eq!(given["part"]["live"]["day"].as_str().unwrap().len(), 10);
    assert_ne!(given["part"]["live"]["day"], "2000-01-01");
    // A tube's figures are read from its model and kept.
    let tube = ask(json!({ "id": "12AX7", "op": "model" })).await.unwrap();
    assert_eq!(tube["part"]["live"]["device"], "triode");
    assert_eq!(tube["part"]["live"]["params"]["kg1"], "1.06e3");
    assert_eq!(tube["part"]["model"], "TRIODE_12AX7");
    // An op-amp's model is written from what its record states, run in
    // an op-amp's test circuit, and made the part's.
    let stated = ask(json!({ "id": "OP07", "op": "stated" })).await.unwrap();
    assert_eq!(stated["part"]["model"], "OP07_LIVE");
    assert_eq!(stated["part"]["live"]["how"], "stated");
    assert_eq!(stated["part"]["live"]["params"]["slew"], "3e-1");
    assert_eq!(stated["part"]["live"]["params"]["gbw"], "6e5");
    assert!(
        stated["part"]["live"]["source"]
            .as_str()
            .unwrap()
            .contains("whose datasheet is https://www.ti.com/lit/ds/symlink/op07.pdf"),
        "{stated}"
    );
    assert!(
        stated["checks"][0]
            .as_str()
            .unwrap()
            .starts_with("OP07_LIVE as opamp: "),
        "{stated}"
    );
    let said = stated["said"].to_string();
    assert!(
        said.contains("GBW 600 kHz, SLEW 300 mV/µs")
            && said
                .contains("as the part's record states them, and written as the model OP07_LIVE")
            && said.contains("ours are used for: IB 0 A, CIN 3.00 pF, ROUT 100 Ω."),
        "{said}"
    );
    let again = ask(json!({ "id": "OP07", "op": "stated" })).await.unwrap();
    assert_eq!(again["changed"], false);
    // A tube somebody has a fit for: Koren's figures given with their
    // source become its model, for both.
    let fitted = ask(json!({ "id": "12AU7", "op": "given", "record": {
        "device": "triode", "how": "typed",
        "params": { "mu": "20", "ex": "1.3", "kg1": "1200", "kp": "90", "kvb": "300",
                    "cgk": "1.6e-12", "rgi": "2000" },
        "source": "a fit of our own to a curve tracer's plot", "license": "none stated",
        "day": TODAY } }))
    .await
    .unwrap();
    assert_eq!(fitted["part"]["model"], "12AU7_LIVE");
    assert!(
        fitted["checks"][0]
            .as_str()
            .unwrap()
            .starts_with("12AU7_LIVE as triode: "),
        "{fitted}"
    );
    let refused = ask(json!({ "id": "12AU7", "op": "given", "record": {
        "device": "triode", "how": "typed", "params": { "mu": "20" },
        "source": "x", "license": "none stated", "day": TODAY } }))
    .await
    .unwrap_err()
    .to_string();
    assert!(
        refused.contains("a tube cannot be written as a model without ex, kg1, kp, kvb"),
        "{refused}"
    );
    drop(server);
}

/// How far back the fit of a diode looks for its breakdown follows from
/// the part's record. It looked 100 V back whatever the part and kept
/// a breakdown only under 95 V: a zener of 150 V was given a card that
/// never breaks down, and played as a plain diode. With what it holds
/// stated the fit looks twice as far and finds it; with nothing stated
/// a zener that does not break down within what the fit looks at is
/// refused, with what to state; and a diode's is still said not to be
/// in the card.
#[tokio::test]
async fn a_fit_looks_as_far_back_as_the_parts_record_says() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let root = format!("{}/../../fixtures", env!("CARGO_MANIFEST_DIR"));
    let import = Import {
        text: std::fs::read_to_string(format!("{root}/models/zener-macro.lib")).unwrap(),
        kind: Some("diode".to_owned()),
        pins: Some(["a", "k"].map(str::to_owned).to_vec()),
        trust: Trust::Generic,
        source: "fixtures/models/zener-macro.lib".to_owned(),
        license: "Apache-2.0".to_owned(),
        ..Import::default()
    };
    let (models, _) = prepare(&runner, Library::generic(), &import, TODAY)
        .await
        .unwrap();
    let library = Library::generic().with(models).unwrap();
    let part = |kind: &str, states: &[(&str, &str)]| Part {
        id: "Z-MACRO".to_owned(),
        kind: kind.to_owned(),
        model: "Z_MACRO_CLASS".to_owned(),
        params: states
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        ..Part::default()
    };
    // Nothing stated: the fit looks 100 V back, which is ours, and a
    // zener that holds all of that is not fitted as a diode.
    let refused = reduce::fit(&runner, &library, &part("zener", &[]), TODAY)
        .await
        .unwrap_err();
    assert_eq!(
        refused,
        "Z_MACRO_CLASS does not break down up to the 95.0 V backwards the fit looks to, and a \
         zener with no breakdown is no zener: the fit looks 100 V back where a part's record \
         states no voltage, which is ours; say what it holds (`daudio parts edit Z-MACRO --set \
         zener_voltage=...`) and it looks twice as far as that"
    );
    // A diode's is said not to be in the card, with why the fit looked
    // no further.
    let plain = reduce::fit(&runner, &library, &part("diode", &[]), TODAY)
        .await
        .unwrap();
    assert!(plain.number("bv").is_none());
    assert!(
        plain.error.contains(
            "It does not break down up to the 95.0 V backwards the fit looks to (ours, where \
             its record states no `voltage`; with one it looks twice as far as that)"
        ),
        "{}",
        plain.error
    );
    // What it holds stated, as a zener's and as a diode's rating: the
    // fit looks 300 V back and finds the 150 V.
    for (kind, states) in [
        ("zener", ("zener_voltage", "150")),
        ("diode", ("voltage", "150")),
    ] {
        let record = reduce::fit(&runner, &library, &part(kind, &[states]), TODAY)
            .await
            .unwrap_or_else(|said| panic!("{kind}: {said}"));
        assert_eq!(record.problems(), Vec::<String>::new());
        let found = record.number("bv").unwrap();
        eprintln!(
            "the {kind} of 150 V: {}; {}",
            record.figures(),
            record.error
        );
        assert!((found / 150.0 - 1.0).abs() < 0.01, "{kind}: {found}");
        assert!(
            record.error.contains(" of where it breaks down"),
            "{}",
            record.error
        );
    }
}

/// A diode whose model is a subcircuit the engine cannot play is fitted
/// by running it; the fit says how far it is from the model, a card
/// stands in for it live, and the circuit is held to ngspice with the
/// subcircuit itself.
#[tokio::test]
async fn a_subcircuit_diode_is_fitted_and_the_fit_is_held_to_the_model() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let root = format!("{}/../../fixtures", env!("CARGO_MANIFEST_DIR"));
    let import = Import {
        text: std::fs::read_to_string(format!("{root}/models/diode-macro.lib")).unwrap(),
        kind: Some("diode".to_owned()),
        pins: Some(["a", "k"].map(str::to_owned).to_vec()),
        trust: Trust::Generic,
        source: "fixtures/models/diode-macro.lib".to_owned(),
        license: "Apache-2.0".to_owned(),
        ..Import::default()
    };
    let (models, _) = prepare(&runner, Library::generic(), &import, TODAY)
        .await
        .unwrap();
    let library = Library::generic().with(models).unwrap();
    let mut part = Part {
        id: "D-MACRO".to_owned(),
        kind: "diode".to_owned(),
        model: "D_MACRO_CLASS".to_owned(),
        ..Part::default()
    };
    assert!(
        reduce::read(&library, &part, TODAY)
            .unwrap_err()
            .contains("is a subcircuit: its figures are fitted, not read")
    );
    let record = reduce::fit(&runner, &library, &part, TODAY).await.unwrap();
    assert_eq!(record.problems(), Vec::<String>::new());
    // The subcircuit is 2 nA, 45 mV to an e-fold (N = 45 mV / 25.86 mV)
    // and 2 ohms: the fit finds each within 2 %.
    let near = |name: &str, right: f64| {
        let found = record.number(name).unwrap();
        assert!((found / right - 1.0).abs() < 0.02, "{name}: {found}");
    };
    near("is", 2e-9);
    near("n", 0.045 / 0.025_864_186);
    near("rs", 2.0);
    assert!(record.number("bv").is_none() && record.number("cjo").is_none());
    assert!(record.error.starts_with("within "), "{}", record.error);
    assert!(
        record
            .error
            .contains(" of the model's forward voltage from "),
        "{}",
        record.error
    );
    // It has no breakdown within what the fit looks at, and the record
    // says that one further back would not be in the card.
    assert!(
        record
            .error
            .contains("It does not break down up to the 95.0 V backwards the fit looks to"),
        "{}",
        record.error
    );
    assert!(record.note.contains("Its charge is not fitted"));
    assert!(record.source.contains("a fit to runs of it in ngspice"));
    eprintln!("the fit: {}; {}", record.figures(), record.error);

    let circuit = with("clipper", &|component| {
        if component["kind"] == "diode" {
            component["part"] = json!("D-MACRO");
            component["model"] = json!("D_MACRO_CLASS");
        }
    });
    // Without the record the engine plays the model as it is written,
    // its source's expression and all, and says so; that too is held
    // to ngspice.
    let written = live::compile(&circuit, &library, 48_000.0, None, None).unwrap();
    let said = written
        .taken
        .iter()
        .find(|taken| taken.reference == "D1")
        .unwrap();
    assert!(
        said.is == "D_MACRO_CLASS, part by part" && said.from.contains("parts of the model"),
        "{said:?}"
    );
    let bent = live::bent(
        &runner,
        &library,
        &daudio_server::sounds::Library::starter_only(),
        &circuit,
        Path::new(""),
        &ProjectPath::root(),
        48_000.0,
        None,
    )
    .await
    .unwrap();
    for one in &bent {
        eprintln!(
            "the clipper as its diodes' model is written, at {} V: fundamental {:.3} dB, \
             harmonics {:.3} dB",
            one.level, one.fundamental, one.harmonics
        );
        assert!(one.meets, "{one:?}");
    }
    part.live = Some(record);
    let catalogue = vec![part];
    let ready = live::ready(&circuit, &library, &catalogue);
    assert_eq!(ready.stands, ["D_MACRO_CLASS"]);
    let mut made = live::compile(&ready.circuit, &ready.playing, 48_000.0, None, None).unwrap();
    live::told(&mut made, &ready, &catalogue);
    let said = &made
        .taken
        .iter()
        .find(|taken| taken.reference == "D1")
        .unwrap()
        .from;
    assert!(
        said.contains("a card stands in for it here, and ngspice runs the model itself")
            && said.contains("D-MACRO's live figures were fitted to the model D_MACRO_CLASS"),
        "{said}"
    );
    // ngspice with the subcircuit, the live engine with the card.
    let bent = live::bent(
        &runner,
        live::Both {
            whole: &library,
            playing: &ready.playing,
            cuts: &[],
        },
        &daudio_server::sounds::Library::starter_only(),
        &ready.circuit,
        Path::new(""),
        &ProjectPath::root(),
        48_000.0,
        None,
    )
    .await
    .unwrap();
    for one in &bent {
        eprintln!(
            "fitted clipper at {} V: fundamental {:.3} dB, harmonics {:.3} dB",
            one.level, one.fundamental, one.harmonics
        );
        assert!(one.meets, "{one:?}");
    }
}

/// The overdrive with parts chosen for its resistors, capacitors and
/// potentiometers: a spread gives a range for its gain and its
/// clipping, the same for the same seed, and ngspice's range for the
/// same draws is the live model's.
#[tokio::test]
async fn a_spread_of_the_overdrive_gives_a_range_for_its_gain_and_its_clipping() {
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let (library, catalogue) = (Library::generic(), seed());
    let sounds = daudio_server::sounds::Library::starter_only();
    let chosen = with("overdrive", &|component| {
        let part = match component["kind"].as_str().unwrap() {
            "resistor" => "R-CF-0.25W-5",
            "capacitor" => "C-X7R-50V",
            "potentiometer" => "POT-16MM-B",
            _ => return,
        };
        component["part"] = json!(part);
    });
    let ask = |asked: spread::Asked, circuit: Circuit| {
        let (runner, sounds, catalogue) = (&runner, &sounds, &catalogue);
        async move {
            spread::spread(
                runner,
                library,
                sounds,
                &circuit,
                catalogue,
                Path::new(""),
                &ProjectPath::root(),
                &asked,
            )
            .await
        }
    };
    // As the fixture is, nothing states a tolerance.
    let none = ask(spread::Asked::default(), fixture("overdrive"))
        .await
        .unwrap_err()
        .join("\n");
    assert!(none.contains("there is nothing to draw"), "{none}");
    assert!(none.contains("C1: no part is chosen for it"), "{none}");

    let found = ask(spread::Asked::default(), chosen.clone()).await.unwrap();
    assert_eq!((found.live.len(), found.seed, found.over), (8, 1, 8));
    assert_eq!(found.plan.varied.len(), 30);
    assert!(found.plan.fixed.is_empty());
    let range = |of: &dyn Fn(&spread::Figures) -> f64| {
        found
            .live
            .iter()
            .fold((f64::MAX, f64::MIN), |(least, most), one| {
                (least.min(of(one)), most.max(of(one)))
            })
    };
    let (gain, thd) = (range(&|one| one.gain), range(&|one| one.thd));
    eprintln!("{}", found.said);
    // With resistors of 5 %, capacitors of 10 % and tracks of 20 % the
    // gain moves, but by decibels and not tens of them, about what it
    // is as written; and so does how hard it clips.
    assert!(gain.1 - gain.0 > 0.2 && gain.1 - gain.0 < 8.0, "{gain:?}");
    assert!(gain.0 < found.written.gain + 0.5 && gain.1 > found.written.gain - 0.5);
    assert!(thd.1 > thd.0 && thd.0 > 0.0, "{thd:?}");
    assert!(
        found
            .live
            .iter()
            .all(|one| one.shape > 0.0 && one.shape < 12.0)
    );
    assert!(
        found.said.contains("8 draws of 30 components"),
        "{}",
        found.said
    );
    assert!(found.said.contains("gain at 1 kHz") && found.said.contains("% distortion"));
    assert!(found.rule.contains("evenly within its part's tolerance"));
    // The same again, and another seed's are others.
    let again = ask(spread::Asked::default(), chosen.clone()).await.unwrap();
    assert_eq!(again.live, found.live);
    let other = ask(
        spread::Asked {
            seed: Some(2),
            ..spread::Asked::default()
        },
        chosen.clone(),
    )
    .await
    .unwrap();
    assert_ne!(other.live, found.live);
    for (asked, why) in [
        (
            spread::Asked {
                draws: Some(0),
                ..spread::Asked::default()
            },
            "from 1 to 64 draws",
        ),
        (
            spread::Asked {
                matched: vec![vec!["R1".to_owned(), "Q1".to_owned()]],
                ..spread::Asked::default()
            },
            "Q1 is not a component whose value is drawn",
        ),
        (
            spread::Asked {
                over: Some(3),
                ..spread::Asked::default()
            },
            "1, 2, 4, 8 or 16 times",
        ),
    ] {
        let refused = ask(asked, chosen.clone()).await.unwrap_err().join("\n");
        assert!(refused.contains(why), "{refused}");
    }
    if !ngspice() {
        return;
    }
    let both = ask(
        spread::Asked {
            draws: Some(3),
            ngspice: true,
            ..spread::Asked::default()
        },
        chosen,
    )
    .await
    .unwrap();
    let (first, theirs) = both.ngspice.clone().unwrap();
    eprintln!("{}", both.said);
    // Draw for draw, ngspice finds the gain and the level the live
    // model does: within the limits the circuit is held to.
    assert!(
        (first.gain - both.written.gain).abs() < 0.2,
        "{first:?} {:?}",
        both.written
    );
    for (ours, theirs) in both.live.iter().zip(&theirs) {
        assert!((ours.gain - theirs.gain).abs() < 0.2, "{ours:?} {theirs:?}");
        assert!(
            (20.0 * (ours.out / theirs.out).log10()).abs() < 0.2,
            "{ours:?} {theirs:?}"
        );
        assert!((ours.thd - theirs.thd).abs() < 0.01, "{ours:?} {theirs:?}");
    }
    assert!(both.said.contains("In ngspice: gain at 1 kHz"));
}

/// The booster is one transistor biased from its own collector, and its
/// part states a gain from 300 to 900: a spread draws the transistor,
/// in cards of its model that ngspice and the live engine both get.
#[tokio::test]
async fn a_spread_draws_a_transistor_within_the_gain_its_part_states() {
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let (library, catalogue) = (Library::generic(), seed());
    let sounds = daudio_server::sounds::Library::starter_only();
    let ask = |asked: spread::Asked| {
        let (runner, sounds, catalogue) = (&runner, &sounds, &catalogue);
        async move {
            spread::spread(
                runner,
                library,
                sounds,
                &fixture("booster"),
                catalogue,
                Path::new(""),
                &ProjectPath::root(),
                &asked,
            )
            .await
        }
    };
    let asked = spread::Asked {
        level: Some(0.01),
        ..spread::Asked::default()
    };
    let found = ask(asked.clone()).await.unwrap();
    eprintln!("{}", found.said);
    assert!(found.plan.varied.is_empty());
    assert_eq!(found.plan.devices.len(), 1);
    let device = &found.plan.devices[0];
    assert_eq!(
        (
            device.reference.as_str(),
            device.part.as_str(),
            device.model.as_str()
        ),
        ("Q1", "2N5088", "QN_SMALL")
    );
    assert_eq!(device.gain, Some((300.0, 900.0)));
    assert!(
        found.said.starts_with(
            "8 draws of 0 components within their parts' tolerances and of 1 transistor or \
             JFET within the range its part states (seed 1)"
        ),
        "{}",
        found.said
    );
    assert!(found.rule.contains(
        "has its gain drawn evenly within it, at the collector current its record states that \
         range for"
    ));
    // The draws differ from one another, and are the same again.
    let gains: Vec<f64> = found.live.iter().map(|one| one.gain).collect();
    let (least, most) = gains
        .iter()
        .fold((f64::MAX, f64::MIN), |(least, most), gain| {
            (least.min(*gain), most.max(*gain))
        });
    assert!(most - least > 0.05 && most - least < 6.0, "{gains:?}");
    assert_eq!(ask(asked.clone()).await.unwrap().live, found.live);
    // With the values alone there is nothing to draw here.
    let none = ask(spread::Asked {
        values_only: true,
        ..asked.clone()
    })
    .await
    .unwrap_err()
    .join("\n");
    assert!(none.contains("there is nothing to draw"), "{none}");
    if !ngspice() {
        return;
    }
    // Draw for draw ngspice has the same transistor: its gain moves as
    // the live model's does.
    let both = ask(spread::Asked {
        draws: Some(4),
        ngspice: true,
        ..asked
    })
    .await
    .unwrap();
    eprintln!("{}", both.said);
    let (_, theirs) = both.ngspice.clone().unwrap();
    for (ours, theirs) in both.live.iter().zip(&theirs) {
        assert!((ours.gain - theirs.gain).abs() < 0.2, "{ours:?} {theirs:?}");
    }
    let moved = |all: &[spread::Figures]| {
        let gains: Vec<f64> = all.iter().map(|one| one.gain).collect();
        gains.iter().copied().fold(f64::MIN, f64::max)
            - gains.iter().copied().fold(f64::MAX, f64::min)
    };
    assert!(moved(&theirs) > 0.05, "{theirs:?}");
}

/// An op-amp whose model is its maker's kind of thing, a macromodel
/// written for PSpice that the live engine cannot play, is fitted by
/// running it: the gain-bandwidth, the slew rate and the swing are the
/// model's own as ngspice shows them, a one-pole model stands in for
/// it live, and ngspice goes on running the model itself.
#[tokio::test]
async fn an_op_amp_s_live_figures_are_fitted_to_runs_of_its_own_model() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let root = format!("{}/../../fixtures", env!("CARGO_MANIFEST_DIR"));
    let import = Import {
        text: std::fs::read_to_string(format!("{root}/models/opamp-pspice-dialect.lib")).unwrap(),
        kind: Some("opamp".to_owned()),
        pins: Some(["out", "-", "+", "v-", "v+"].map(str::to_owned).to_vec()),
        trust: Trust::Generic,
        source: "fixtures/models/opamp-pspice-dialect.lib".to_owned(),
        license: "Apache-2.0".to_owned(),
        ..Import::default()
    };
    let (models, _) = prepare(&runner, Library::generic(), &import, TODAY)
        .await
        .unwrap();
    assert_eq!(models[0].about.dialect, "pspice");
    let library = Library::generic().with(models).unwrap();
    let mut part = Part {
        id: "OP-MACRO".to_owned(),
        kind: "opamp".to_owned(),
        model: "OPAMP_PSPICE_CLASS".to_owned(),
        params: [("rin".to_owned(), "10M".to_owned())].into(),
        ..Part::default()
    };
    // Not read from it, and the refusal says what to do.
    let refused = reduce::read(&library, &part, TODAY).unwrap_err();
    assert!(
        refused.contains("has them fitted to runs of that model"),
        "{refused}"
    );
    let record = reduce::fit(&runner, &library, &part, TODAY).await.unwrap();
    assert_eq!(record.problems(), Vec::<String>::new());
    eprintln!(
        "the fit: {}; {}; {}",
        record.figures(),
        record.error,
        record.note
    );
    // The macromodel is 1.9 mS into 106 pF, with 1.38 mA at most, and
    // stops 2 V from each supply: 2.85 MHz, 13 V/µs, 2 V.
    let near = |name: &str, right: f64, within: f64| {
        let found = record.number(name).unwrap();
        assert!((found / right - 1.0).abs() < within, "{name}: {found}");
    };
    near("gbw", 1.9e-3 / (std::f64::consts::TAU * 106e-12), 0.1);
    near("slew", 1.38e-3 / 106e-12 / 1e6, 0.1);
    near("swing", 2.0, 0.1);
    // What the runs do not give is the record's, then ours, each said.
    near("rin", 1e7, 1e-9);
    assert_eq!(
        (record.how.as_str(), record.of.as_str()),
        ("fitted", "OPAMP_PSPICE_CLASS")
    );
    assert!(
        record
            .note
            .contains("Measured on the model in ngspice: GBW "),
        "{}",
        record.note
    );
    assert!(
        record.note.contains("From the part's record: RIN "),
        "{}",
        record.note
    );
    assert!(
        record
            .note
            .contains("Neither the model's runs nor the record give, and ours are used for: AOL "),
        "{}",
        record.note
    );
    assert!(record.source.contains("a fit to runs of it in ngspice"));

    let circuit = with("overdrive", &|component| {
        if component["kind"] == "opamp" {
            component["part"] = json!("OP-MACRO");
            component["model"] = json!("OPAMP_PSPICE_CLASS");
        }
    });
    part.live = Some(record);
    let catalogue = vec![part];
    let ready = live::ready(&circuit, &library, &catalogue);
    assert_eq!(ready.stands, ["OPAMP_PSPICE_CLASS"]);
    let mut made = live::compile(&ready.circuit, &ready.playing, 48_000.0, None, None).unwrap();
    live::told(&mut made, &ready, &catalogue);
    let said = &made
        .taken
        .iter()
        .find(|taken| taken.kind == "opamp")
        .unwrap()
        .from;
    assert!(
        said.contains("OP-MACRO's live figures were fitted to the model OPAMP_PSPICE_CLASS"),
        "{said}"
    );
    // ngspice with the macromodel, read as PSpice; the live engine with
    // the one pole.
    let bent = live::bent(
        &runner,
        live::Both {
            whole: &library,
            playing: &ready.playing,
            cuts: &[],
        },
        &daudio_server::sounds::Library::starter_only(),
        &ready.circuit,
        Path::new(""),
        &ProjectPath::root(),
        48_000.0,
        None,
    )
    .await
    .unwrap();
    for one in &bent {
        eprintln!(
            "fitted overdrive at {} V: fundamental {:.3} dB, harmonics {:.3} dB",
            one.level, one.fundamental, one.harmonics
        );
        assert!(one.meets, "{one:?}");
    }
}
