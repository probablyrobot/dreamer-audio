//! The model library: every model that comes with the app does what its
//! kind does, and a model from outside is brought in, checked and used.
//! The tests that run a model need ngspice and are skipped with a note
//! where there is none, except under `DAUDIO_SIM_TESTS=required`.

use std::fs;

use daudio_core::ProjectPath;
use daudio_core::analysis::{Analysis, Kind};
use daudio_core::circuit::Circuit;
use daudio_core::models::{Library, ModelKind, Trust};
use daudio_core::parts::Part;
use daudio_server::db::Database;
use daudio_server::git::Git;
use daudio_server::models::{
    Import, ImportError, check, chosen, library, measured_jfet, plays_live, prepare, remove,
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
        // The base, which a transistor of the class holds within
        // millivolts. The collector is where the gain puts it, with the
        // one resistor from it to the base that sets the bias: volts
        // apart between two transistors of a class, as between two of a
        // type.
        ("booster", "\"QN_SMALL\"", "\"Q2N5088_CLASS\"", "b"),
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
                &daudio_server::sounds::Library::starter_only(),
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

#[test]
fn text_that_would_run_a_command_or_read_a_file_is_not_taken() {
    // The simulator does what a deck says, and a model is tried in one
    // as soon as it is brought in: these stop before that.
    let library = Library::generic();
    for (text, why) in [
        (
            ".subckt X a k\n.control\nshell touch /tmp/daudio-test-never\n.endc\n.ends\n",
            "the text is not SPICE models: line 2: `.control` is no part of a device's \
             description (a model holds only .model, .param, .func, elements and comments), \
             and a model with it is not taken",
        ),
        (
            ".subckt X a k\n.include /etc/passwd\n.ends\n",
            "the text is not SPICE models: line 2: `.include` is no part of a device's \
             description (a model holds only .model, .param, .func, elements and comments), \
             and a model with it is not taken",
        ),
        (
            ".subckt X a k\n.lib /etc/hosts tt\n.ends\n",
            "the text is not SPICE models: line 2: `.lib` is no part of a device's \
             description (a model holds only .model, .param, .func, elements and comments), \
             and a model with it is not taken",
        ),
        (
            ".model /tmp/evil SW(RON=1)\n",
            "the text is not SPICE models: line 1: `/tmp/evil` is not a name for a model: use \
             letters, digits, `_`, `-`, `.` and `+`, beginning with a letter or a digit",
        ),
        (
            ".model ../../x SW(RON=1)\n",
            "the text is not SPICE models: line 1: `../../x` is not a name for a model: use \
             letters, digits, `_`, `-`, `.` and `+`, beginning with a letter or a digit",
        ),
    ] {
        let import = Import {
            text: text.to_owned(),
            kind: Some("diode".to_owned()),
            pins: Some(["a", "k"].map(str::to_owned).to_vec()),
            ..Import::default()
        };
        assert_eq!(refusal(chosen(library, &import, TODAY)), why);
    }
}

#[test]
fn a_database_from_elsewhere_cannot_carry_a_command_or_a_path() {
    // A synced repository's database is someone else's writing. Models
    // are put in it here as they could be there: past the import.
    let directory = TempDir::new().unwrap();
    let git = Git::with_env(&[
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ]);
    let (Initialized::Created(repository) | Initialized::AlreadyThere(repository)) =
        Repository::init(&directory.path().join("projects"), &git).unwrap();
    let mut database = Database::open(&repository.database()).unwrap();
    let sound = Library::parse(".model D_OWN D(IS=1e-14)\n").unwrap();
    let sound = sound.get("D_OWN").unwrap().clone();
    let outside = directory.path().join("evil");
    let absolute = outside.display().to_string();
    let with = |name: &str, text: String| daudio_core::models::Model {
        name: name.to_owned(),
        text,
        ..sound.clone()
    };
    database
        .put_models(&[
            sound.clone(),
            with(
                "D_SHELL",
                ".model D_SHELL D(IS=1e-14)\n.control\nshell touch x\n.endc\n".to_owned(),
            ),
            with(
                "D_READS",
                ".model D_READS D(IS=1e-14)\n.include /etc/passwd\n".to_owned(),
            ),
            with(&absolute, format!(".model {absolute} SW(RON=1)\n")),
            with("../../climbs", ".model ../../climbs SW(RON=1)\n".to_owned()),
        ])
        .unwrap();

    // Read back, only the sound one is a model; the others are said.
    let (read, notes) = library(&database).unwrap();
    assert!(read.get("D_OWN").is_some());
    for name in ["D_SHELL", "D_READS", absolute.as_str(), "../../climbs"] {
        assert!(read.get(name).is_none(), "{name}");
    }
    assert_eq!(notes.len(), 4, "{notes:?}");
    for name in ["D_SHELL", "D_READS"] {
        let said = format!(
            "an imported model is left out: {name}: its text is not the one device it is \
             named for"
        );
        assert!(notes.contains(&said), "{notes:?}");
    }
    assert_eq!(
        notes
            .iter()
            .filter(|note| note.contains("is not a name for a model"))
            .count(),
        2
    );
    // No netlist is given them either.
    let text: String = read.models().map(|model| model.text.as_str()).collect();
    assert!(!text.contains(".control") && !text.contains(".include"));

    // Taken out, each goes into the trash and nowhere else, whatever
    // its name says.
    let trash = repository.trash_dir().join("models");
    for name in [absolute.as_str(), "../../climbs"] {
        remove(&mut database, &repository, name).unwrap();
    }
    assert!(!outside.with_extension("lib").exists());
    assert!(!directory.path().join("evil.lib").exists());
    assert!(!repository.trash_dir().join("../climbs.lib").exists());
    assert!(!repository.trash_dir().join("../../climbs.lib").exists());
    let mut kept: Vec<String> = fs::read_dir(&trash)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    kept.sort();
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert!(
        kept.iter()
            .all(|file| file.ends_with(".lib") && !file.contains('/'))
    );
    assert!(
        kept.contains(&"model.._.._climbs.lib".to_owned()),
        "{kept:?}"
    );
    // What is kept of a row that was no model is comments, all of it.
    let text = fs::read_to_string(trash.join("model.._.._climbs.lib")).unwrap();
    assert!(text.lines().all(|line| line.starts_with('*')), "{text}");
    assert!(text.contains("* .model ../../climbs SW(RON=1)"), "{text}");
    // Nothing was written anywhere above the trash but the trash.
    let above: Vec<String> = fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(above, ["projects"], "{above:?}");
    let (now, notes) = library(&database).unwrap();
    assert!(now.get("D_OWN").is_some());
    assert_eq!(notes.len(), 2);
}

/// Every transistor that comes with the app and states a range is run
/// as a part that is within it: the model a circuit is given for it
/// (its class's, moved so that its gain is the middle of the record's
/// range at the current the record states it for) measures inside the
/// range there, and a JFET's in both of its ranges. A part added to the
/// seed with a range its class's model is outside of is run within its
/// own all the same, and this holds it. One stated at a current away
/// from the three a gain is measured at anyway (a power transistor's
/// ampere) is measured at its own.
#[tokio::test]
async fn every_seed_transistor_that_states_a_range_is_run_within_it() {
    use daudio_core::modelfigures::{Verdict, compared};
    use daudio_server::modelfigures::measured;
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let seed = daudio_core::parts::seed();
    let library = Library::generic().clone().with_parts(&seed);
    let (mut held, mut beyond) = (Vec::new(), Vec::new());
    for part in &seed {
        let Some(ranges) = part.ranges().filter(|_| !part.model.is_empty()) else {
            continue;
        };
        let component: daudio_core::circuit::Component =
            serde_json::from_value(serde_json::json!({
                "ref": "Q1", "kind": part.kind, "model": part.model, "part": part.id, "pins": {}
            }))
            .unwrap();
        let own = daudio_core::netlist::own_model(&component, &library)
            .unwrap_or_else(|| panic!("{} is given no model of its own", part.id));
        let name = own.name.clone();
        let with = library.with([own]).unwrap();
        let figures = measured(&runner, &with, &name, &part.kind).await.unwrap();
        let beside = compared(&figures, part);
        assert!(!beside.is_empty(), "{}", part.id);
        if ranges.gain.is_some() {
            // The gain is measured at 100 µA, 1 mA and 10 mA: the one
            // nearest the current the record's range is stated for is
            // the one the record speaks of.
            let at = ranges
                .gain_at
                .unwrap_or(daudio_core::parts::Ranges::GAIN_AT);
            if at > 0.1 {
                // A power transistor's, stated at an ampere: measured
                // there, beside its record.
                let figures = daudio_server::modelfigures::measured_beside(
                    &runner, &with, &name, &part.kind, part,
                )
                .await
                .unwrap();
                let there = figures.last().unwrap();
                assert!(
                    there
                        .how
                        .contains("the current its record states its gain at"),
                    "{}: {}",
                    part.id,
                    there.how
                );
                let (least, most) = ranges.gain.unwrap();
                let middle = (least * most).sqrt();
                eprintln!("{}: {} at 1 A for {middle}", part.id, there.value);
                assert!(
                    (least..=most).contains(&there.value)
                        && (there.value / middle - 1.0).abs() < 0.1,
                    "{}: {} {}",
                    part.id,
                    there.value,
                    there.how
                );
                beyond.push(part.id.as_str());
                continue;
            }
            let nearest = if at < 3.2e-4 {
                0
            } else if at < 3.2e-3 {
                1
            } else {
                2
            };
            let gains: Vec<_> = beside.iter().filter(|one| one.name == "gain").collect();
            assert_eq!(gains.len(), 3, "{}: {beside:?}", part.id);
            assert_eq!(
                gains[nearest].verdict,
                Verdict::Agrees,
                "{}: {beside:?}",
                part.id
            );
            // And it is the middle of the range there, to one part in
            // ten: what the card's large currents and its collector's
            // voltage add is left out of where it is put.
            let (least, most) = ranges.gain.unwrap();
            let middle = (least * most).sqrt();
            assert!(
                (gains[nearest].value / middle - 1.0).abs() < 0.1,
                "{}: {} for {middle}",
                part.id,
                gains[nearest].value
            );
        } else {
            assert!(
                beside.iter().all(|one| one.verdict == Verdict::Agrees),
                "{}: {beside:?}",
                part.id
            );
        }
        held.push(part.id.as_str());
    }
    // The ones there are now: a part that loses its range drops out of
    // the check, and that is seen here.
    assert_eq!(
        held,
        [
            "2N3904", "2N3906", "2N5088", "2N5089", "2N5457", "2N5458", "BC547B", "BC549C",
            "BC550C", "BC557B", "BC560C", "J201", "MPF102"
        ]
    );
    assert_eq!(beyond, ["MJL1302A", "MJL3281A"]);
}

/// Every op-amp that comes with the app and names a class's model is
/// run as itself: the model a circuit is given for it, written from
/// its record's figures, measures what the record states. Its class's
/// model, as it is, does not for the ones named here, which is why it
/// is not what is run.
#[tokio::test]
async fn every_seed_opamp_is_run_with_the_figures_its_record_states() {
    use daudio_core::modelfigures::{Verdict, compared};
    use daudio_server::modelfigures::measured;
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let seed = daudio_core::parts::seed();
    let library = Library::generic().clone().with_parts(&seed);
    let (mut held, mut class_differs) = (Vec::new(), Vec::new());
    for part in seed.iter().filter(|part| part.kind == "opamp") {
        if part.model.is_empty() {
            continue;
        }
        let component: daudio_core::circuit::Component =
            serde_json::from_value(serde_json::json!({
                "ref": "U1", "kind": "opamp", "model": part.model, "part": part.id, "pins": {}
            }))
            .unwrap();
        let own = daudio_core::netlist::own_model(&component, &library)
            .unwrap_or_else(|| panic!("{} is given no model of its own", part.id));
        let name = own.name.clone();
        let with = library.with([own]).unwrap();
        let beside = compared(
            &measured(&runner, &with, &name, "opamp").await.unwrap(),
            part,
        );
        let stated: Vec<_> = beside
            .iter()
            .filter(|one| one.verdict != Verdict::NotStated)
            .collect();
        assert!(
            stated.len() >= 2 && stated.iter().all(|one| one.verdict == Verdict::Agrees),
            "{}: {beside:?}",
            part.id
        );
        held.push(part.id.as_str());
        let class = compared(
            &measured(&runner, &library, &part.model, "opamp")
                .await
                .unwrap(),
            part,
        );
        if class.iter().any(|one| one.verdict == Verdict::Differs) {
            class_differs.push(part.id.as_str());
        }
    }
    assert_eq!(held, ["NE5532", "NJM4558", "OPA2134", "TL071", "TL072"]);
    assert_eq!(
        class_differs,
        ["NE5532", "NJM4558", "OPA2134", "TL071", "TL072"]
    );
}

#[tokio::test]
async fn a_models_figures_are_measured_and_held_against_a_parts_record() {
    use daudio_core::modelfigures::{Verdict, compared};
    use daudio_core::parts::Part;
    use daudio_server::modelfigures::measured;
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let library = Library::generic().clone();
    let of = |figures: &[daudio_core::modelfigures::Figure], name: &str| -> Vec<f64> {
        figures
            .iter()
            .filter(|figure| figure.name == name)
            .map(|figure| figure.value)
            .collect()
    };

    // A transistor's gain at three currents, a decade apart: the models
    // that come with the app have a BF of 450 and of 380, and less gain
    // at a small current, as ISE says.
    for (model, kind, least, most) in [
        ("QN_SMALL", "npn", 250.0, 450.0),
        ("QP_SMALL", "pnp", 220.0, 380.0),
    ] {
        let figures = measured(&runner, &library, model, kind).await.unwrap();
        let gains = of(&figures, "gain");
        assert_eq!(gains.len(), 3, "{figures:?}");
        assert!(
            gains.iter().all(|gain| (least..most).contains(gain)),
            "{gains:?}"
        );
        assert!(gains[0] < gains[1] && gains[1] < gains[2], "{gains:?}");
        assert!(figures[0].how.starts_with("at 10"), "{figures:?}");
        assert!(figures[1].how.contains("1.00 mA with 5.6"), "{figures:?}");
    }

    // A JFET: what it carries with its gate at its source, and the gate
    // voltage that cuts it off, which is its VTO.
    let figures = measured(&runner, &library, "JN_LOW", "jfet_n")
        .await
        .unwrap();
    let (idss, cut_off) = (of(&figures, "idss")[0], of(&figures, "vgs_off")[0]);
    assert!((0.5e-3..0.7e-3).contains(&idss), "{figures:?}");
    assert!((-0.85..-0.75).contains(&cut_off), "{figures:?}");
    let j201 = daudio_core::parts::seed()
        .into_iter()
        .find(|part| part.id == "J201")
        .unwrap();
    assert!(
        compared(&figures, &j201)
            .iter()
            .all(|one| one.verdict == Verdict::Agrees)
    );

    // A zener holds its voltage; a diode that is none breaks down where
    // its model says, which is no 5.1 V.
    let figures = measured(&runner, &library, "D_Z5", "zener").await.unwrap();
    assert!((5.0..5.3).contains(&figures[0].value), "{figures:?}");
    let zener = Part {
        id: "Z5V1".to_owned(),
        kind: "zener".to_owned(),
        params: [("zener_voltage".to_owned(), "5.1".to_owned())].into(),
        ..Part::default()
    };
    assert_eq!(compared(&figures, &zener)[0].verdict, Verdict::Agrees);
    let other = measured(&runner, &library, "D_SIGNAL", "zener")
        .await
        .unwrap();
    assert_eq!(compared(&other, &zener)[0].verdict, Verdict::Differs);

    // An op-amp: the macro-model in the range of a TL072 was written to
    // 3 MHz and 13 V/µs, and stops short of its supplies.
    let figures = measured(&runner, &library, "OPAMP_JFET", "opamp")
        .await
        .unwrap();
    let gbw = of(&figures, "gbw")[0];
    let slew = of(&figures, "slew")[0];
    let swing = of(&figures, "swing");
    assert!((2.7e6..3.3e6).contains(&gbw), "{figures:?}");
    assert!((11.0..15.0).contains(&slew), "{figures:?}");
    assert_eq!(swing.len(), 2, "{figures:?}");
    assert!(
        swing.iter().all(|short| (1.0..3.0).contains(short)),
        "{figures:?}"
    );
    // Beside a record that states what this class of op-amp is, it
    // agrees; beside the TL072's, which states its maker's sheet (a
    // faster part than the class), it is said to differ in both.
    let tl072 = daudio_core::parts::seed()
        .into_iter()
        .find(|part| part.id == "TL072")
        .unwrap();
    let class = Part {
        params: [("gbw", "3M"), ("slew", "13")]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
        ..tl072.clone()
    };
    let held = compared(&figures, &class);
    assert!(
        held.iter()
            .filter(|one| one.name != "swing")
            .all(|one| one.verdict == Verdict::Agrees),
        "{held:?}"
    );
    let held = compared(&figures, &tl072);
    let verdict = |name: &str| held.iter().find(|one| one.name == name).unwrap().verdict;
    assert_eq!(verdict("swing"), Verdict::Agrees, "{held:?}");
    assert_eq!(verdict("gbw"), Verdict::Differs, "{held:?}");
    assert_eq!(verdict("slew"), Verdict::Differs, "{held:?}");

    // A kind whose record has no figure a circuit measures gives none.
    assert!(
        measured(&runner, &library, "TRIODE_12AX7", "triode")
            .await
            .unwrap()
            .is_empty()
    );

    // Brought in beside a record: what it did is said, and kept in the
    // model's note. One that is not the part's is still a model, and is
    // kept with that said.
    let record = |least: &str, most: &str| Part {
        id: "2N5088".to_owned(),
        kind: "npn".to_owned(),
        params: [
            ("gain_min".to_owned(), least.to_owned()),
            ("gain_max".to_owned(), most.to_owned()),
        ]
        .into(),
        ..Part::default()
    };
    let import = Import {
        beside: Some(record("300", "900")),
        ..bjt()
    };
    let (models, imported) = prepare(&runner, &library, &import, TODAY).await.unwrap();
    let text = imported.text();
    assert!(
        text.contains("Q2N5088_CLASS beside the record of 2N5088:"),
        "{text}"
    );
    assert!(
        text.contains("agrees with the record's 300 to 900"),
        "{text}"
    );
    assert!(!text.contains("DIFFERS"), "{text}");
    assert!(text.contains("not its datasheet read again"), "{text}");
    assert_eq!(
        models[0].about.note,
        "Held against the record of 2N5088 on 2026-12-25: gain as the record says."
    );
    assert_eq!(imported.models[0].note, models[0].about.note);

    let import = Import {
        beside: Some(record("50", "150")),
        ..bjt()
    };
    let (models, imported) = prepare(&runner, &library, &import, TODAY).await.unwrap();
    assert!(
        imported
            .text()
            .contains("DIFFERS from the record's 50 to 150"),
        "{}",
        imported.text()
    );
    assert!(
        models[0]
            .about
            .note
            .ends_with("gain NOT as the record says."),
        "{}",
        models[0].about.note
    );

    // A record that is none is refused before anything is run.
    let import = Import {
        beside: Some(Part {
            id: "X\n.control".to_owned(),
            ..record("1", "2")
        }),
        ..bjt()
    };
    assert!(!refusal(prepare(&runner, &library, &import, TODAY).await).is_empty());

    // Without a record nothing is measured and nothing is said of one.
    let (models, imported) = prepare(&runner, &library, &bjt(), TODAY).await.unwrap();
    assert!(imported.figures.is_empty() && models[0].about.note.is_empty());
}

/// A model written for PSpice, which ngspice will not run as it reads a
/// model itself, is tried with ngspice's PSpice behaviour set, kept as
/// such, and run that way wherever it is used; a deck of our own
/// writing gives the same answers read either way.
#[tokio::test]
async fn a_model_written_for_pspice_is_found_to_be_one_and_run_as_one() {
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
    let import = Import {
        text: fixture("models/opamp-pspice-dialect.lib"),
        ..opamp()
    };
    let (had, _) = library(&database).unwrap();
    let (models, imported) = prepare(&runner, &had, &import, TODAY).await.unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].about.dialect, "pspice");
    let said = imported.text();
    assert!(
        said.contains(
            "note: OPAMP_PSPICE_CLASS is read as PSpice: ngspice would not run it as it reads \
             a model itself, and does with its PSpice behaviour set (ngbehavior=psa)."
        ),
        "{said}"
    );
    assert!(said.contains("as a follower on +-15 V it gives"), "{said}");
    // It is kept as one, and a database read again has it so.
    database.put_models(&models).unwrap();
    let (all, left_out) = library(&database).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let kept = all.get("OPAMP_PSPICE_CLASS").unwrap();
    assert_eq!(kept.about.dialect, "pspice");
    assert!(daudio_server::models::kept_text(kept).contains("* dialect: pspice\n"));
    assert!(
        daudio_server::models::Listed::of(kept, false)
            .text()
            .contains("read as: PSpice (ngbehavior=psa)")
    );
    // The model the fixture's circuit names is ngspice's own, and its
    // netlist says nothing; with this one in its place the netlist says
    // how it is read, under another hash, and runs.
    let text = fixture("circuits/overdrive.json");
    assert!(text.contains("\"model\": \"OPAMP_AUDIO\""), "{text}");
    let circuit = |text: &str| Circuit::from_json(text).unwrap();
    let native = daudio_core::netlist::netlist(
        &circuit(&text),
        &all,
        daudio_core::netlist::Options::default(),
    )
    .unwrap();
    assert!(!native.pspice && !native.text.contains("PSpice"));
    let swapped = text.replace(
        "\"model\": \"OPAMP_AUDIO\"",
        "\"model\": \"OPAMP_PSPICE_CLASS\"",
    );
    let made = daudio_core::netlist::netlist(
        &circuit(&swapped),
        &all,
        daudio_core::netlist::Options::default(),
    )
    .unwrap();
    assert!(made.pspice);
    assert!(
        made.text
            .contains("* Read as PSpice (ngbehavior=psa), for OPAMP_PSPICE_CLASS\n"),
        "{}",
        made.text
    );
    let mut analysis = Analysis::new("op", Kind::Op);
    analysis.limit = None;
    let mut rests = Vec::new();
    for text in [&text, &swapped] {
        let report = run_on(
            &runner,
            &all,
            &daudio_server::sounds::Library::starter_only(),
            circuit(text),
            directory.path(),
            &ProjectPath::root(),
            &analysis,
        )
        .await
        .unwrap();
        rests.push(
            report
                .table("nets")
                .unwrap()
                .column("voltage")
                .unwrap()
                .to_vec(),
        );
    }
    // Another op-amp of the same class: every net rests near where it did.
    for (ours, theirs) in rests[0].iter().zip(&rests[1]) {
        assert!((ours - theirs).abs() < 0.05, "{rests:?}");
    }
    // Our own decks, read as PSpice: the same answers, for every kind
    // of device we write: to the last digit for the transistors and
    // the op-amps, and to a part in a thousand million for the tubes,
    // whose expressions ngspice then works out in another order. This
    // is what says that reading a whole deck that way, for one model
    // in it, changes nothing of the rest.
    for name in ["booster", "overdrive", "power-amp", "tube-amp"] {
        let native = daudio_core::netlist::netlist(
            &circuit(&fixture(&format!("circuits/{name}.json"))),
            &all,
            daudio_core::netlist::Options::default(),
        )
        .unwrap();
        assert!(!native.pspice, "{name}");
        let as_pspice = daudio_core::netlist::Netlist {
            pspice: true,
            ..native.clone()
        };
        assert_ne!(native.hash(), as_pspice.hash());
        let mut both = Vec::new();
        for netlist in [native, as_pspice] {
            let outcome = runner
                .run(daudio_server::sim::Request {
                    project: None,
                    name: "either".to_owned(),
                    netlist,
                    analysis: daudio_server::sim::Analysis::op(),
                    limit: std::time::Duration::from_secs(120),
                })
                .await
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            both.push((outcome.cached, outcome.plots.clone()));
        }
        let (ours, theirs) = (&both[0].1, &both[1].1);
        assert_eq!(ours.len(), theirs.len(), "{name}");
        for (ours, theirs) in ours.iter().zip(theirs) {
            assert_eq!(ours.vectors.len(), theirs.vectors.len(), "{name}");
            for (ours, theirs) in ours.vectors.iter().zip(&theirs.vectors) {
                assert_eq!(ours.name, theirs.name, "{name}");
                for (a, b) in ours.real.iter().zip(&theirs.real) {
                    let near = (a - b).abs() <= 1e-9 * a.abs().max(b.abs()) + 1e-12;
                    assert!(near, "{name}: {} is {a} and {b}", ours.name);
                    if name != "tube-amp" {
                        assert_eq!(a, b, "{name}: {}", ours.name);
                    }
                }
            }
        }
        // And neither is the other's kept result.
        assert!(!both[1].0, "{name}");
    }
}

fn tube(file: &str, kind: &str, pins: &[&str], beside: Option<Part>) -> Import {
    Import {
        text: fixture(&format!("models/{file}")),
        kind: Some(kind.to_owned()),
        pins: Some(pins.iter().map(|pin| (*pin).to_owned()).collect()),
        trust: Trust::Generic,
        source: format!("fixtures/models/{file}"),
        license: "Apache-2.0".to_owned(),
        beside,
        ..Import::default()
    }
}

fn tube_part(id: &str, kind: &str, params: &[(&str, &str)]) -> Part {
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

/// A tube's model is held to its part at the operating point the
/// part's own sheet states, and to no other; whether its grid and its
/// screen take current is measured; and whether the live engine plays
/// it is said when it is brought in.
#[tokio::test]
async fn a_tubes_model_is_measured_at_its_parts_own_point_and_said_to_play_live_or_not() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);

    // A record with no point: nothing is measured, and it says what to
    // give, since a tube's figures are at its sheet's point.
    let bare = tube_part("TRI-BARE", "triode", &[("mu", "60")]);
    let (_, imported) = prepare(
        &runner,
        Library::generic(),
        &tube(
            "triode-grid-current.lib",
            "triode",
            &["p", "g", "k"],
            Some(bare),
        ),
        TODAY,
    )
    .await
    .unwrap();
    assert!(
        imported.notes.iter().any(|note| note.contains(
            "its figures were not held against the record of TRI-BARE: the record of TRI-BARE \
             does not state the operating point its sheet's figures are at (`point_plate`, \
             `point_grid` are missing)"
        )),
        "{:?}",
        imported.notes
    );

    // With its point. The record's figures here are the ones this
    // made-up model gives, but for the plate resistance, which is said
    // to be three times what it is.
    let stated = tube_part(
        "TRI-TEST",
        "triode",
        &[
            ("point_plate", "250"),
            ("point_grid", "-2"),
            ("plate_current", "6.4m"),
            ("gm", "3.8"),
            ("mu", "60"),
            ("plate_resistance", "46k"),
        ],
    );
    let (models, imported) = prepare(
        &runner,
        Library::generic(),
        &tube(
            "triode-grid-current.lib",
            "triode",
            &["p", "g", "k"],
            Some(stated.clone()),
        ),
        TODAY,
    )
    .await
    .unwrap();
    let text = &imported.figures[0];
    eprintln!("{text}\n{:?}", imported.notes);
    let found = |name: &str| {
        imported.compared[0]
            .1
            .iter()
            .find(|one| one.name == name)
            .unwrap_or_else(|| panic!("no {name} in {text}"))
            .clone()
    };
    use daudio_core::modelfigures::Verdict;
    for name in ["plate_current", "gm", "mu"] {
        assert_eq!(found(name).verdict, Verdict::Agrees, "{name}: {text}");
    }
    assert_eq!(
        found("plate_resistance").verdict,
        Verdict::Differs,
        "{text}"
    );
    assert!(
        found("plate_current")
            .how
            .contains("at 250 V on its plate and -2.00 V on its grid"),
        "{text}"
    );
    // Its grid takes current with the grid at the cathode: the law it
    // is written with gives 4e-4 * 0.4^1.5 = 101 µA, less what the
    // kilohm it is read through takes off.
    let grid = found("grid_current");
    assert_eq!(grid.verdict, Verdict::NotStated);
    assert!((60e-6..101e-6).contains(&grid.value), "{text}");
    assert!(
        imported
            .notes
            .iter()
            .any(|note| note.starts_with("TRIODE_GRID_CLASS is played live as it is written")),
        "{:?}",
        imported.notes
    );

    // The triode that comes with the app has a grid that conducts
    // through a diode, which at the cathode's voltage is nothing.
    let library = Library::generic().clone().with(models).unwrap();
    let shipped = daudio_server::modelfigures::measured_beside(
        &runner,
        &library,
        "TRIODE_12AX7",
        "triode",
        &stated,
    )
    .await
    .unwrap();
    let grid = shipped
        .iter()
        .find(|one| one.name == "grid_current")
        .unwrap();
    assert!(grid.value.abs() < 1e-7, "{grid:?}");

    // A pentode whose screen takes what the plate gives up, beside
    // Koren's, whose screen does not know where the plate is.
    let power = tube_part(
        "PEN-TEST",
        "pentode",
        &[
            ("point_plate", "250"),
            ("point_screen", "250"),
            ("point_grid", "-12"),
        ],
    );
    let (models, imported) = prepare(
        &runner,
        Library::generic(),
        &tube(
            "pentode-screen-knee.lib",
            "pentode",
            &["p", "g2", "g1", "k"],
            Some(power.clone()),
        ),
        TODAY,
    )
    .await
    .unwrap();
    eprintln!("{}\n{:?}", imported.figures[0], imported.notes);
    let value = |figures: &[daudio_core::modelfigures::Figure], name: &str| {
        figures
            .iter()
            .find(|one| one.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .value
    };
    let library = Library::generic().clone().with(models).unwrap();
    let mut rises = Vec::new();
    for model in ["PENTODE_KNEE_CLASS", "PENTODE_EL34"] {
        let figures = daudio_server::modelfigures::measured_beside(
            &runner, &library, model, "pentode", &power,
        )
        .await
        .unwrap();
        rises.push(value(&figures, "screen_current_low") / value(&figures, "screen_current"));
    }
    // A tenth of the cathode's current at the point; with the plate at
    // 25 V the plate has 0.9 * (1 - e^(-25/15)) of it and the screen
    // the other 27 %: 2.7 times.
    assert!((rises[0] - 2.7).abs() < 0.1, "{rises:?}");
    assert!((rises[1] - 1.0).abs() < 0.01, "{rises:?}");
    assert!(
        imported
            .notes
            .iter()
            .any(|note| note.starts_with("PENTODE_KNEE_CLASS is played live as it is written")),
        "{:?}",
        imported.notes
    );
    // A pentode's record needs its screen's voltage too.
    let unscreened = tube_part(
        "PEN-BARE",
        "pentode",
        &[("point_plate", "250"), ("point_grid", "-12")],
    );
    let refused = daudio_server::modelfigures::measured_beside(
        &runner,
        &library,
        "PENTODE_EL34",
        "pentode",
        &unscreened,
    )
    .await
    .unwrap_err();
    assert!(refused.contains("(`point_screen` is missing)"), "{refused}");

    // One the engine does not play is kept all the same, for ngspice,
    // and says so; a circuit with it is not played.
    let (models, imported) = prepare(
        &runner,
        Library::generic(),
        &tube("triode-gas-current.lib", "triode", &["p", "g", "k"], None),
        TODAY,
    )
    .await
    .unwrap();
    let note = imported
        .notes
        .iter()
        .find(|note| note.starts_with("TRIODE_GAS_CLASS is not played live: "))
        .unwrap_or_else(|| panic!("{:?}", imported.notes));
    eprintln!("{note}");
    assert!(
        note.contains("reads a current")
            && note.contains("ngspice runs it")
            && note.contains("live play of such a circuit is refused"),
        "{note}"
    );
    let library = Library::generic().clone().with(models).unwrap();
    assert!(plays_live(&library, "TRIODE_GAS_CLASS", "triode").is_err());
    assert!(plays_live(&library, "TRIODE_12AX7", "triode").is_ok());
}

/// An op-amp whose record says which way its input current flows is
/// run with it flowing that way: an input on a megohm rests above the
/// ground where it flows out (a PNP input stage) and below where it
/// flows in. A record that does not say is run as before, flowing in,
/// and the run says that is assumed. The live engine plays each as
/// ngspice runs it.
#[tokio::test]
async fn an_opamps_input_current_flows_the_way_its_record_says() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let part = |id: &str, way: Option<&str>| {
        let mut part: Part = serde_json::from_value(serde_json::json!({
            "id": id, "kind": "opamp", "model": "OPAMP_AUDIO",
            "params": {"gbw": "3M", "slew": "1", "ib": "100n"},
        }))
        .unwrap();
        if let Some(way) = way {
            part.params
                .insert("ib_direction".to_owned(), way.to_owned());
        }
        part
    };
    let parts = [
        part("MADE-OUT", Some("out")),
        part("MADE-IN", Some("in")),
        part("MADE-UNSAID", None),
    ];
    let library = Library::generic().clone().with_parts(&parts);
    let follower = |part: &str| {
        let text = serde_json::json!({
            "format": 1, "name": "Follower",
            "components": [
                {"ref": "R1", "kind": "resistor", "value": "1M", "pins": {"1": "in", "2": "plus"}},
                {"ref": "U1", "kind": "opamp", "model": "OPAMP_AUDIO", "part": part,
                 "pins": {"+": "plus", "-": "out", "v+": "vp", "v-": "vn", "out": "out"}},
            ],
            "nets": [{"name": "gnd", "class": "ground"}, {"name": "vp", "class": "supply"},
                     {"name": "vn", "class": "supply"}],
            "ports": [
                {"name": "+15V", "kind": "supply", "net": "vp", "voltage": "15"},
                {"name": "-15V", "kind": "supply", "net": "vn", "voltage": "-15"},
                {"name": "in", "kind": "input", "net": "in", "source": {"kind": "ideal"}},
                {"name": "out", "kind": "output", "net": "out",
                 "load": {"kind": "resistive", "resistance": "10k"}},
            ],
        });
        Circuit::from_json(&text.to_string()).unwrap()
    };
    let mut analysis = Analysis::new("rest", Kind::Op);
    analysis.limit = None;
    for (id, rests, says) in [
        (
            "MADE-OUT",
            0.1,
            "an input current of 100 nA out of each input",
        ),
        (
            "MADE-IN",
            -0.1,
            "an input current of 100 nA into each input",
        ),
        (
            "MADE-UNSAID",
            -0.1,
            "an input current of 100 nA (taken to flow into each input: its record does not say \
             which way)",
        ),
    ] {
        let report = run_on(
            &runner,
            &library,
            &daudio_server::sounds::Library::starter_only(),
            follower(id),
            directory.path(),
            &ProjectPath::root(),
            &analysis,
        )
        .await
        .unwrap();
        let out = report
            .table("nets")
            .unwrap()
            .value("out", "voltage")
            .unwrap();
        eprintln!("{id}: its output rests at {out} V");
        assert!((out - rests).abs() < 2e-3, "{id}: {out}");
        assert!(
            report.notes.iter().any(|note| note.contains(says)),
            "{id}: {:?}",
            report.notes
        );
        let bent = daudio_server::live::bent_with(
            &runner,
            &library,
            &daudio_server::sounds::Library::starter_only(),
            &follower(id),
            std::path::Path::new(""),
            &ProjectPath::root(),
            48_000.0,
            None,
            daudio_server::live::Asked::default(),
        )
        .await
        .unwrap();
        assert!(
            !bent.is_empty() && bent.iter().all(|one| one.meets),
            "{id}: {bent:?}"
        );
    }
    // The model written from a record for live play has it the same
    // way, and its note says which.
    for (one, written, says) in [
        (
            &parts[0],
            "Ibp inp 0 -1e-7",
            "flows out of its inputs, as its record says",
        ),
        (
            &parts[1],
            "Ibp inp 0 1e-7",
            "flows into its inputs, as its record says",
        ),
        (
            &parts[2],
            "Ibp inp 0 1e-7",
            "is taken to flow into its inputs: the record does not",
        ),
    ] {
        let record = daudio_server::reduce::stated(one, TODAY).unwrap();
        assert_eq!(record.problems(), Vec::<String>::new(), "{}", one.id);
        let card = record.card("X_LIVE");
        assert!(card.contains(written), "{}: {card}", one.id);
        assert!(record.note.contains(says), "{}: {}", one.id, record.note);
    }
    // What is neither way is a problem of the record.
    let mut wrong = part("MADE-WRONG", Some("sideways"));
    wrong.source = "made up".to_owned();
    assert!(
        wrong
            .problems()
            .iter()
            .any(|problem| problem.starts_with("ib_direction is `in`")),
        "{:?}",
        wrong.problems()
    );
}

/// A tube whose grid takes current, driven through a resistor until it
/// does: the live engine with the model as it is written, against
/// ngspice with the same model.
#[tokio::test]
async fn a_grid_that_takes_current_is_played_as_ngspice_runs_it() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let (models, _) = prepare(
        &runner,
        Library::generic(),
        &tube("triode-grid-current.lib", "triode", &["p", "g", "k"], None),
        TODAY,
    )
    .await
    .unwrap();
    let library = Library::generic().clone().with(models).unwrap();
    let stage = |model: &str| {
        let text = serde_json::json!({
            "format": 1, "name": "Stage",
            "components": [
                {"ref": "R1", "kind": "resistor", "value": "220k", "pins": {"1": "in", "2": "g"}},
                {"ref": "V1", "kind": "triode", "model": model,
                 "pins": {"p": "p", "g": "g", "k": "k"}},
                {"ref": "R2", "kind": "resistor", "value": "100k", "pins": {"1": "vcc", "2": "p"}},
                {"ref": "R3", "kind": "resistor", "value": "1.5k", "pins": {"1": "k", "2": "gnd"}},
                {"ref": "C1", "kind": "capacitor", "value": "100n", "pins": {"1": "p", "2": "out"}},
            ],
            "nets": [{"name": "gnd", "class": "ground"}, {"name": "vcc", "class": "supply"}],
            "ports": [
                {"name": "B+", "kind": "supply", "net": "vcc", "voltage": "250"},
                {"name": "in", "kind": "input", "net": "in", "source": {"kind": "ideal"}},
                {"name": "out", "kind": "output", "net": "out",
                 "load": {"kind": "resistive", "resistance": "1M"}},
            ],
        });
        Circuit::from_json(&text.to_string()).unwrap()
    };
    let asked = daudio_server::live::Asked {
        levels: Some([0.1, 2.0, 8.0]),
        ..Default::default()
    };
    let mut second = Vec::new();
    for model in ["TRIODE_GRID_CLASS", "TRIODE_12AX7"] {
        let bent = daudio_server::live::bent_with(
            &runner,
            &library,
            &daudio_server::sounds::Library::starter_only(),
            &stage(model),
            std::path::Path::new(""),
            &ProjectPath::root(),
            48_000.0,
            None,
            asked,
        )
        .await
        .unwrap();
        for one in &bent {
            eprintln!(
                "{model} at {} V: out {:.3} V in ngspice, {:.3} V live; fundamental {:.3} dB, \
                 harmonics {:.3} dB",
                one.level, one.out_ngspice, one.out_live, one.fundamental, one.harmonics
            );
            assert!(one.meets, "{model}: {one:?}");
        }
        second.push(bent[2].ngspice[0]);
    }
    eprintln!("second harmonic at 8 V: {second:?}");
}
