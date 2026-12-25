//! The model library: every model that comes with the app does what its
//! kind does, and a model from outside is brought in, checked and used.
//! The tests that run a model need ngspice and are skipped with a note
//! where there is none, except under `DAUDIO_SIM_TESTS=required`.

use std::fs;

use daudio_core::ProjectPath;
use daudio_core::analysis::{Analysis, Kind};
use daudio_core::circuit::Circuit;
use daudio_core::models::{Library, ModelKind, Trust};
use daudio_server::db::Database;
use daudio_server::git::Git;
use daudio_server::models::{
    Import, ImportError, check, chosen, library, measured_jfet, prepare, remove,
};
use daudio_server::projects::{Initialized, Repository};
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

fn fixture(name: &str) -> String {
    let path = format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn runner(directory: &TempDir) -> Runner {
    Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {})
}

const TODAY: &str = "2026-12-25";

fn bjt() -> Import {
    Import {
        text: fixture("models/2n5088-class.lib"),
        trust: Trust::Measured,
        what: "a 2N5088 from the drawer".to_owned(),
        source: "fixtures/models/2n5088-class.lib".to_owned(),
        license: "Apache-2.0".to_owned(),
        ..Import::default()
    }
}

fn opamp() -> Import {
    Import {
        text: fixture("models/tl072-class.lib"),
        kind: Some("opamp".to_owned()),
        pins: Some(["out", "-", "+", "v-", "v+"].map(str::to_owned).to_vec()),
        trust: Trust::Vendor,
        source: "https://example.com/tl072.lib".to_owned(),
        ..Import::default()
    }
}

fn triode() -> Import {
    Import {
        text: fixture("models/12ax7-class.lib"),
        kind: Some("triode".to_owned()),
        pins: Some(["k", "g", "p"].map(str::to_owned).to_vec()),
        trust: Trust::Generic,
        ..Import::default()
    }
}

fn refusal<T: std::fmt::Debug>(result: Result<T, ImportError>) -> String {
    match result {
        Err(ImportError::Refused(problems)) => problems.join("\n"),
        other => panic!("{other:?}"),
    }
}

fn failure<T: std::fmt::Debug>(result: Result<T, ImportError>) -> String {
    match result {
        Err(ImportError::Failed(why)) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn every_shipped_model_says_what_it_is_and_what_it_is_for() {
    let library = Library::generic();
    assert!(library.models().count() >= 40);
    for model in library.models() {
        let about = &model.about;
        assert!(
            about.shipped && about.trust == Trust::Generic,
            "{}",
            model.name
        );
        assert!(
            !about.what.is_empty(),
            "{} does not say what it is",
            model.name
        );
        assert!(!about.kinds.is_empty(), "{} is for nothing", model.name);
        for kind in &about.kinds {
            let ours = daudio_core::models::pins_of(kind)
                .unwrap_or_else(|| panic!("{}: {kind} is not a kind", model.name));
            if let ModelKind::Subcircuit(pins) = &model.kind {
                assert_eq!(pins.len(), ours.len(), "{}", model.name);
            }
        }
    }
    // The classes the issue names, by the part someone would ask for.
    for (part, model) in [
        ("2N5088", "QN_SMALL"),
        ("tl072", "OPAMP_JFET"),
        ("12AX7", "TRIODE_12AX7"),
        ("J201", "JN_LOW"),
        ("2N7000", "MN_SMALL"),
        ("1N34A", "D_GE"),
        ("GZ34", "RECT_GZ34"),
    ] {
        let like: Vec<&str> = library.like(part).iter().map(|m| m.name.as_str()).collect();
        assert_eq!(like, [model], "{part}");
    }
}

#[tokio::test]
async fn every_shipped_model_does_what_its_kind_does() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let library = Library::generic();
    let mut said = Vec::new();
    for model in library.models() {
        // The ones inside others are not a component's model alone.
        if model.about.what.contains("used inside") {
            continue;
        }
        for kind in &model.about.kinds {
            match check(&runner, library, &model.name, kind).await {
                Ok(did) => said.push(did),
                Err(error) => panic!("{} as {kind}: {error}", model.name),
            }
        }
    }
    let said = said.join("\n");
    println!("{said}");
    // The three classes the issue names.
    for model in [
        "QN_SMALL as npn",
        "OPAMP_JFET as opamp",
        "TRIODE_12AX7 as triode",
    ] {
        assert!(said.contains(model), "{model}");
    }
    assert!(
        said.contains("D_Z5 as zener") && said.contains("breaks down at 5."),
        "{said}"
    );
    assert!(said.contains("D_SIGNAL as diode") && said.contains("blocks 100 V"));
}

#[tokio::test]
async fn models_from_outside_are_checked_kept_and_used() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let git = Git::with_env(&[
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ]);
    let (Initialized::Created(repository) | Initialized::AlreadyThere(repository)) =
        Repository::init(&directory.path().join("projects"), &git).unwrap();
    let mut database = Database::open(&repository.database()).unwrap();

    for (import, name, kind, did) in [
        (bjt(), "Q2N5088_CLASS", "npn", "a current gain of"),
        (
            opamp(),
            "TL072_CLASS",
            "opamp",
            "as a follower on +-15 V it gives",
        ),
        (
            triode(),
            "TRIODE_12AX7_CLASS",
            "triode",
            "its plate rests at",
        ),
    ] {
        let (had, _) = library(&database).unwrap();
        let (models, imported) = prepare(&runner, &had, &import, TODAY).await.unwrap();
        assert!(
            imported
                .checks
                .iter()
                .any(|check| check.starts_with(&format!("{name} as {kind}: "))
                    && check.contains(did)),
            "{:?}",
            imported.checks
        );
        database.put_models(&models).unwrap();
        let (now, notes) = library(&database).unwrap();
        assert!(notes.is_empty());
        let model = now.get(name).unwrap();
        assert_eq!(model.about.kinds, [kind]);
        assert_eq!(model.about.imported, TODAY);
        assert!(!model.about.shipped);
    }

    let (all, _) = library(&database).unwrap();
    // What is known of each came back out of the database.
    let bjt = all.get("q2n5088_class").unwrap();
    assert_eq!(bjt.about.trust, Trust::Measured);
    assert_eq!(bjt.about.what, "a 2N5088 from the drawer");
    assert_eq!(bjt.about.license, "Apache-2.0");
    assert_eq!(bjt.text.lines().count(), 3);
    let opamp = all.get("TL072_CLASS").unwrap();
    assert_eq!(opamp.about.source, "https://example.com/tl072.lib");
    assert_eq!(
        opamp.pins.as_deref().unwrap(),
        ["out", "-", "+", "v-", "v+"]
    );
    assert_eq!(opamp.needs, ["TL072_CLASS_CLAMP"]);
    // The model it brought with it is a diode's, and nobody's by name.
    let clamp = all.get("TL072_CLASS_CLAMP").unwrap();
    assert_eq!(clamp.about.kinds, ["diode", "led", "zener"]);
    assert!(clamp.about.what.is_empty());

    // The same again writes nothing.
    database.close().unwrap();
    let before = fs::read(repository.database()).unwrap();
    let mut database = Database::open(&repository.database()).unwrap();
    let (models, _) = {
        let mut again = triode();
        again.replace = true;
        let (had, _) = library(&database).unwrap();
        prepare(&runner, &had, &again, TODAY).await.unwrap()
    };
    database.put_models(&models).unwrap();
    database.close().unwrap();
    assert_eq!(fs::read(repository.database()).unwrap(), before);
    let mut database = Database::open(&repository.database()).unwrap();
    let dump = database.dump().unwrap();
    assert!(
        dump.contains("INSERT INTO \"model\" VALUES('Q2N5088_CLASS', 'npn', '', 'measured',"),
        "{dump}"
    );
    assert!(dump.contains("'out - + v- v+', 'vendor'"), "{dump}");

    // Each is used by a circuit: the booster with the imported transistor,
    // the overdrive with the imported op-amp, the tube amplifier with the
    // imported triode.
    for (circuit, from, to, net) in [
        ("booster", "\"QN_SMALL\"", "\"Q2N5088_CLASS\"", "c"),
        ("overdrive", "\"OPAMP_AUDIO\"", "\"TL072_CLASS\"", "o1"),
        (
            "tube-amp",
            "\"TRIODE_12AX7\"",
            "\"TRIODE_12AX7_CLASS\"",
            "p1a",
        ),
    ] {
        let text = fixture(&format!("circuits/{circuit}.json"));
        assert!(text.contains(from), "{circuit}");
        let mut analysis = Analysis::new("op", Kind::Op);
        analysis.limit = None;
        let mut rests = Vec::new();
        for text in [text.clone(), text.replace(from, to)] {
            let report = run_on(
                &runner,
                &all,
                Circuit::from_json(&text).unwrap(),
                directory.path(),
                &ProjectPath::root(),
                &analysis,
            )
            .await
            .unwrap_or_else(|error| panic!("{circuit}: {error}"));
            rests.push(report.table("nets").unwrap().value(net, "voltage").unwrap());
        }
        // Another model of the same class: near, and not the same.
        let (shipped, imported) = (rests[0], rests[1]);
        assert!(shipped != imported, "{circuit}: {net} did not move");
        assert!(
            (shipped - imported).abs() < 0.25 * shipped.abs().max(1.0),
            "{circuit}: {net} rests at {shipped} and at {imported}"
        );
    }

    // Taken out, its text is in the trash and can be brought in again.
    let removed = remove(&mut database, &repository, "tl072_class").unwrap();
    assert_eq!(removed.name, "TL072_CLASS");
    let kept = fs::read_to_string(repository.trash_dir().join("models/TL072_CLASS.lib")).unwrap();
    assert!(kept.contains("* pins: out - + v- v+\n") && kept.contains(".subckt TL072_CLASS out"));
    let (now, _) = library(&database).unwrap();
    assert!(now.get("TL072_CLASS").is_none() && now.get("TL072_CLASS_CLAMP").is_some());
    assert_eq!(
        refusal(remove(&mut database, &repository, "TL072_CLASS")),
        "there is no imported model named TL072_CLASS"
    );
    assert_eq!(
        refusal(remove(&mut database, &repository, "QN_SMALL")),
        "QN_SMALL comes with the app and cannot be removed"
    );
}

#[tokio::test]
async fn a_model_that_does_not_do_what_its_kind_does_is_refused() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let library = Library::generic();

    // The op-amp's pins taken in the order they come: its output is on
    // our non-inverting input.
    let mut wrong = opamp();
    wrong.pins = None;
    let why = failure(prepare(&runner, library, &wrong, TODAY).await);
    assert!(
        why.starts_with("TL072_CLASS does not do what a opamp does in its test circuit: ")
            && why.contains("its pins are in another order than was said"),
        "{why}"
    );
    // The triode upside down.
    let mut wrong = triode();
    wrong.pins = None;
    let why = failure(prepare(&runner, library, &wrong, TODAY).await);
    assert!(why.contains("it is not biased as a triode is"), "{why}");
    // A model that names a model nobody has.
    let broken = Import {
        text: ".subckt BROKEN p g k\nD1 g k NOT_THERE\nR1 p k 100k\n.ends\n".to_owned(),
        kind: Some("triode".to_owned()),
        trust: Trust::Generic,
        ..Import::default()
    };
    let why = failure(prepare(&runner, library, &broken, TODAY).await);
    assert!(
        why.starts_with("BROKEN did not run in the test circuit of a triode: "),
        "{why}"
    );
    // A resistor is not a diode.
    let broken = Import {
        text: ".model LEAK D(IS=1 N=1 RS=1 BV=0.6 IBV=1)\n".to_owned(),
        trust: Trust::Generic,
        ..Import::default()
    };
    let why = failure(prepare(&runner, library, &broken, TODAY).await);
    assert!(
        why.contains("it conducts backwards as it does forwards"),
        "{why}"
    );
}

#[tokio::test]
async fn a_measured_jfet_is_the_part_on_the_bench() {
    let import = measured_jfet("J201_A", "n", "-0.62", "0.31m", "").unwrap();
    assert_eq!(
        import.text,
        ".model J201_A NJF(VTO=-6.2e-1 BETA=7.71724031e-4 LAMBDA=5e-3 RD=15 RS=15 CGS=5p CGD=3p IS=1p)\n"
    );
    assert_eq!(import.trust, Trust::Measured);
    assert_eq!(
        import.what,
        "N-channel JFET as measured: pinch-off -620 mV, saturation current 310 µA"
    );
    for (channel, volts, amperes, why) in [
        ("x", "-1", "1m", "a JFET's channel is n or p, not `x`"),
        (
            "n",
            "minus one",
            "1m",
            "`minus one` is not a voltage, such as -1.2",
        ),
        (
            "p",
            "2",
            "30",
            "a saturation current of 30 is out of a JFET's range (1 uA to 1 A)",
        ),
    ] {
        assert_eq!(
            refusal(measured_jfet("J1", channel, volts, amperes, "")),
            why
        );
    }
    assert_eq!(
        refusal(measured_jfet("my jfet", "n", "-1", "1m", "")),
        "`my jfet` cannot be a model's name: letters, digits and _ only"
    );

    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let (models, imported) = prepare(&runner, Library::generic(), &import, TODAY)
        .await
        .unwrap();
    assert_eq!(models[0].about.kinds, ["jfet_n"]);
    // What the test circuit reads is what was measured, to a few percent:
    // the model's own resistances and the 10M under the source are in it.
    let check = &imported.checks[0];
    let number = |after: &str| -> f64 {
        let rest = &check[check.find(after).unwrap() + after.len()..];
        rest.split_whitespace().next().unwrap().parse().unwrap()
    };
    let (amperes, volts) = (number("saturation current of "), number("pinch-off near "));
    assert!((amperes - 310.0).abs() < 10.0, "{check}");
    assert!((volts + 600.0).abs() < 40.0, "{check}");
}

#[test]
fn what_cannot_be_taken_is_refused_with_what_to_say() {
    let library = Library::generic();
    let chosen = |import: &Import| refusal(chosen(library, import, TODAY));

    let mut import = opamp();
    import.kind = None;
    assert_eq!(
        chosen(&import),
        "TL072_CLASS is a subcircuit with the pins out inn inp vn vp: say what kind of \
         component it is a model of (opamp, triode, npn, ...)"
    );
    import.kind = Some("op-amp".to_owned());
    assert_eq!(
        chosen(&import),
        "op-amp is not a kind of component that has a model"
    );
    import.kind = Some("triode".to_owned());
    import.pins = None;
    assert_eq!(
        chosen(&import),
        "TL072_CLASS has the pins out inn inp vn vp and a triode has p g k: say which of the \
         triode's pins goes on each of the model's, in the model's order, with 0 for one to \
         hold at the ground"
    );
    for (pins, why) in [
        (
            vec!["out", "-", "+", "v-"],
            "TL072_CLASS: the subcircuit has 5 pins and the map names 4",
        ),
        (
            vec!["out", "-", "+", "v-", "vcc"],
            "TL072_CLASS: `vcc` is not a pin of a opamp (it has +, -, v+, v-, out); write `0` \
             for a pin to hold at the ground",
        ),
        (
            vec!["out", "-", "+", "v-", "0"],
            "TL072_CLASS: the map leaves out the opamp's pin `v+`",
        ),
        (
            vec!["out", "-", "-", "v-", "v+"],
            "TL072_CLASS: the map leaves out the opamp's pin `+`",
        ),
    ] {
        let mut import = opamp();
        import.pins = Some(pins.into_iter().map(str::to_owned).collect());
        assert_eq!(chosen(&import), why);
    }

    let text = |text: &str| Import {
        text: text.to_owned(),
        trust: Trust::Vendor,
        ..Import::default()
    };
    assert_eq!(
        chosen(&text("R1 1 2 1k\n")),
        "the text has no .model line and no .subckt block in it"
    );
    assert_eq!(
        chosen(&text(".subckt A 1 2\nR1 1 2 1k\n")),
        "the text is not SPICE models: the .subckt A has no .ends"
    );
    assert_eq!(
        chosen(&text(".model QN_SMALL NPN(BF=100)\n")),
        "QN_SMALL is the name of a model that comes with the app; one of your own needs \
         another name"
    );
    let mut named = text(".model A D(IS=1n)\n.model B NPN(BF=100)\n");
    named.names = vec!["C".to_owned()];
    assert_eq!(chosen(&named), "the text has no model named C; it has A, B");
    named.names = vec!["b".to_owned()];
    named.kind = Some("pnp".to_owned());
    assert_eq!(
        chosen(&named),
        "B is a .model of type NPN, which is for npn and not for pnp"
    );
    // Named, only it comes; a diode's model can be said to be a zener's.
    named.kind = None;
    let models = daudio_server::models::chosen(library, &named, TODAY).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(
        (models[0].name.as_str(), &models[0].about.kinds[..]),
        ("B", &["npn".to_owned()][..])
    );
    let mut zener = text(".model Z D(BV=6.2)\n");
    zener.kind = Some("zener".to_owned());
    let models = daudio_server::models::chosen(library, &zener, TODAY).unwrap();
    assert_eq!(models[0].about.kinds, ["zener"]);

    // One that was imported is replaced only when that is asked.
    let had = library.with(models).unwrap();
    assert_eq!(
        refusal(daudio_server::models::chosen(&had, &zener, TODAY)),
        "a model named Z was imported before; say to replace it, or remove it first"
    );
    zener.replace = true;
    assert!(daudio_server::models::chosen(&had, &zener, TODAY).is_ok());
}
