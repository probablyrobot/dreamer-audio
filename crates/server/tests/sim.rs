//! Runs: the queue, cancelling, the time limit, results that are kept,
//! and ngspice's complaints said about our parts.
//!
//! The tests that need ngspice are skipped with a note where there is
//! none, except under `DAUDIO_SIM_TESTS=required`. The others give the
//! runner a stand-in script, so they run everywhere.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use daudio_core::Event;
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_core::netlist::{NameMap, Netlist, Options, netlist};
use daudio_server::sim::{
    Analysis, Ngspice, Plot, Request, Runner, SimError, State, Tran, Vector, raw,
};
use tempfile::TempDir;

/// Whether there is an ngspice to run.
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

type Events = Arc<Mutex<Vec<Event>>>;

/// A runner that keeps its results in `kept`, and the events it sends.
fn runner(ngspice: Result<Ngspice, SimError>, kept: &Path) -> (Runner, Events) {
    let events: Events = Arc::default();
    let seen = events.clone();
    let runner = Runner::with(ngspice, kept.to_owned(), move |event| {
        seen.lock().unwrap().push(event);
    });
    (runner, events)
}

fn reference(name: &str) -> Netlist {
    let file = format!(
        "{}/../../fixtures/circuits/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let circuit = Circuit::from_json(&fs::read_to_string(file).unwrap()).unwrap();
    netlist(&circuit, Library::generic(), Options::default()).unwrap()
}

fn request(netlist: Netlist, analysis: Analysis, limit: Duration) -> Request {
    Request {
        project: None,
        name: "test".to_owned(),
        netlist,
        analysis,
        limit,
    }
}

/// A resistor and a capacitor driven by a sine: quick to write, and as
/// slow to run as the analysis asks.
fn filter() -> Netlist {
    Netlist {
        text: "* filter\nV1 in 0 SIN(0 1 1e3)\nR1 in out 1e3\nC1 out 0 1e-7\n".to_owned(),
        map: NameMap::default(),
    }
}

fn long_transient() -> Analysis {
    Analysis {
        tran: Some(Tran {
            step: 1e-6,
            stop: 60.0,
            start: 0.0,
            max_step: None,
        }),
        save: vec!["v(out)".to_owned()],
        ..Analysis::default()
    }
}

const MINUTE: Duration = Duration::from_secs(60);

#[tokio::test]
async fn the_reference_circuits_run_and_their_results_are_kept() {
    if !ngspice() {
        return;
    }
    let kept = TempDir::new().unwrap();
    let (runner, events) = runner(Ngspice::find(), kept.path());
    for (name, out) in [
        ("overdrive", "v(out)"),
        ("tube-amp", "v(spk)"),
        ("power-amp", "v(spk)"),
    ] {
        let first = runner
            .run(request(reference(name), Analysis::op(), MINUTE))
            .await
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(!first.cached);
        assert_eq!(first.plots.len(), 1, "{name}");
        assert_eq!(first.plots[0].name, "Operating Point");
        let at_rest = first.plots[0].vector(out).unwrap().real[0];
        assert!(at_rest.abs() < 0.05, "{name}: {out} rests at {at_rest}");
        // The same run again is read, not run.
        let again = runner
            .run(request(reference(name), Analysis::op(), MINUTE))
            .await
            .unwrap();
        assert!(again.cached);
        assert_eq!(again.plots, first.plots);
        assert_eq!(again.notes, first.notes);
    }
    let overdrive = runner
        .run(request(reference("overdrive"), Analysis::op(), MINUTE))
        .await
        .unwrap();
    let reference_voltage = overdrive.plots[0].vector("v(vref)").unwrap().real[0];
    assert!(
        (reference_voltage - 4.49).abs() < 0.01,
        "{reference_voltage}"
    );

    // A sweep: complex numbers, one for each frequency.
    let sweep = Analysis {
        lines: vec![".ac dec 10 10 100k".to_owned()],
        save: vec!["v(out)".to_owned()],
        end: Some(1e5),
        ..Analysis::default()
    };
    let swept = runner
        .run(request(reference("overdrive"), sweep, MINUTE))
        .await
        .unwrap();
    let plot = &swept.plots[0];
    assert_eq!(plot.name, "AC Analysis");
    assert_eq!(plot.points(), 41);
    assert_eq!(plot.vector("frequency").unwrap().real[40].round(), 1e5);
    assert!(plot.vector("v(out)").unwrap().imag.is_some());

    // Each run that ran started and finished; a kept one only finished.
    let events = events.lock().unwrap();
    let started = events
        .iter()
        .filter(|event| matches!(event, Event::RunStarted { .. }))
        .count();
    let finished: Vec<bool> = events
        .iter()
        .filter_map(|event| match event {
            Event::RunFinished {
                ok, cached, error, ..
            } => {
                assert!(*ok && error.is_none());
                Some(*cached)
            }
            _ => None,
        })
        .collect();
    assert_eq!(started, 4);
    assert_eq!(
        finished,
        [false, true, false, true, false, true, true, false]
    );
    // Nothing is left of the directories the runs were made in.
    let left: Vec<String> = fs::read_dir(kept.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("run-"))
        .collect();
    assert_eq!(left, Vec::<String>::new());
}

#[tokio::test]
async fn a_long_run_says_how_far_it_is_and_stops_when_cancelled() {
    if !ngspice() {
        return;
    }
    let kept = TempDir::new().unwrap();
    let (runner, events) = runner(Ngspice::find(), kept.path());
    let id = runner.submit(request(filter(), long_transient(), MINUTE));
    let started = Instant::now();
    loop {
        let status = runner.status(id).unwrap();
        if status.state == State::Running && status.progress.is_some_and(|progress| progress > 0.0)
        {
            assert!(status.progress.unwrap() < 0.5);
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "{status:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let asked = Instant::now();
    assert!(runner.cancel(id));
    assert_eq!(runner.wait(id).await.unwrap_err(), SimError::Cancelled);
    assert!(asked.elapsed() < Duration::from_secs(2));
    let status = runner.status(id).unwrap();
    assert_eq!(status.state, State::Cancelled);
    assert_eq!(status.error.as_deref(), Some("the run was cancelled"));
    // There is nothing left to cancel, and nothing was kept.
    assert!(!runner.cancel(id));
    assert_eq!(fs::read_dir(kept.path()).unwrap().count(), 0);
    let events = events.lock().unwrap();
    assert!(matches!(events[0], Event::RunStarted { id: started, .. } if started == id));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::RunProgress { .. }))
    );
    assert!(matches!(
        events.last().unwrap(),
        Event::RunFinished { ok: false, error: Some(error), .. } if error == "the run was cancelled"
    ));
}

#[tokio::test]
async fn a_run_is_stopped_at_its_time_limit() {
    if !ngspice() {
        return;
    }
    let kept = TempDir::new().unwrap();
    let (runner, _) = runner(Ngspice::find(), kept.path());
    let limit = Duration::from_millis(300);
    let started = Instant::now();
    let error = runner
        .run(request(filter(), long_transient(), limit))
        .await
        .unwrap_err();
    assert_eq!(error, SimError::TimedOut(limit));
    assert_eq!(
        error.to_string(),
        "the run was stopped after 0.3 s, its time limit"
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(runner.jobs()[0].state, State::Failed);
}

#[tokio::test]
async fn ngspice_s_complaints_name_our_parts() {
    if !ngspice() {
        return;
    }
    let kept = TempDir::new().unwrap();
    let (runner, _) = runner(Ngspice::find(), kept.path());
    // The generator refuses a net that floats, so one is written in by
    // hand: two capacitors in series.
    let mut floating = reference("booster");
    floating.text.push_str("C8 o mid 1e-9\nC9 mid 0 1e-9\n");
    floating
        .map
        .nodes
        .insert("mid".to_owned(), "mid".to_owned());
    floating
        .map
        .on
        .insert("mid".to_owned(), vec!["C8".to_owned(), "C9".to_owned()]);
    for _ in 0..2 {
        // Twice: a run that failed is not kept.
        let error = runner
            .run(request(floating.clone(), Analysis::op(), MINUTE))
            .await
            .unwrap_err();
        let SimError::Failed { troubles, log } = &error else {
            panic!("{error:?}");
        };
        assert_eq!(
            error.to_string(),
            "the net mid (on it: C8 and C9) has no defined voltage: no direct current can reach \
             it from the rest of the circuit (ngspice: singular matrix)"
        );
        assert_eq!(troubles[0].at, ["nets.mid", "C8", "C9"]);
        assert!(log.contains("singular matrix"));
    }

    let mut unknown = reference("booster");
    unknown.text = unknown.text.replace("Q1 c b 0 QN_SMALL", "Q1 c b 0 BC549");
    let error = runner
        .run(request(unknown, Analysis::op(), MINUTE))
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "the model bc549 of Q1 is not in the netlist"
    );
}

/// A script in place of ngspice. It writes down each deck it is given and
/// its environment, and gives `canned` as its results when the deck has
/// `cure` in it; otherwise it fails as ngspice does when it finds no
/// operating point.
/// A program that is open for writing cannot be started ("text file
/// busy"), and a test's stand-in is in that state for a moment whenever
/// another thread starts a program just then: its child holds every file
/// this process has open until it becomes that program. Such a program is
/// there, and is waited for, where it used to be called missing.
#[cfg(unix)]
#[tokio::test]
async fn a_program_that_is_busy_for_a_moment_is_waited_for() {
    use std::os::unix::fs::PermissionsExt as _;
    let directory = TempDir::new().unwrap();
    let script = directory.path().join("ngspice");
    fs::write(&script, "#!/bin/sh\necho '** ngspice-45 : a stand-in'\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    for _ in 0..20 {
        // Open for writing, as the forked child of another thread has it.
        let held = fs::File::options().append(true).open(&script).unwrap();
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(held);
        });
        let found = Ngspice::at(script.clone());
        letting_go.join().unwrap();
        assert!(found.is_ok(), "{found:?}");
    }
    // One that is not there is still missing, and said at once.
    let started = std::time::Instant::now();
    let absent = Ngspice::at(directory.path().join("nothing"));
    assert!(matches!(absent, Err(SimError::Missing(_))), "{absent:?}");
    assert!(started.elapsed() < Duration::from_millis(400));
}

#[cfg(unix)]
fn stand_in(directory: &Path, cure: &str) -> (Ngspice, PathBuf) {
    use std::os::unix::fs::PermissionsExt as _;
    let canned = directory.join("canned.raw");
    fs::write(
        &canned,
        raw::written(&[Plot {
            name: "Operating Point".to_owned(),
            vectors: vec![Vector {
                name: "v(out)".to_owned(),
                kind: "voltage".to_owned(),
                real: vec![4.5],
                imag: None,
            }],
        }]),
    )
    .unwrap();
    let seen = directory.join("seen.txt");
    let script = directory.join("ngspice");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--version\" ]; then echo '** ngspice-45 : a stand-in'; exit 0; fi\n\
             echo \"run $* in $PWD with home $HOME\" >> {seen}\n\
             env | sort >> {seen}\n\
             grep '^.options' deck.cir >> {seen}\n\
             if grep -q '{cure}' deck.cir; then cp {canned} out.raw; echo 'No. of Data Rows : 1'\n\
             else echo 'Error: The operating point could not be simulated successfully.'; \
             echo 'DC solution failed -'; fi\n",
            seen = seen.display(),
            canned = canned.display(),
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    (Ngspice::at(script).unwrap(), seen)
}

#[cfg(unix)]
#[tokio::test]
async fn a_run_that_does_not_converge_is_helped_in_order_and_says_so() {
    let directory = TempDir::new().unwrap();
    let kept = directory.path().join("kept");
    let (ngspice, seen) = stand_in(directory.path(), "gminsteps=200");
    assert_eq!(ngspice.version, (45, 0));
    let (runner, _) = runner(Ok(ngspice), &kept);
    let outcome = runner
        .run(request(filter(), Analysis::op(), MINUTE))
        .await
        .unwrap();
    assert_eq!(outcome.plots[0].vector("v(out)").unwrap().real, [4.5]);
    assert_eq!(
        outcome.notes,
        [
            "this is ngspice 45; dreamer-audio is measured against 47, and results may differ",
            "the run did not converge as asked; it did with gmin stepping"
        ]
    );
    let seen = fs::read_to_string(seen).unwrap();
    // As asked, then with the supplies stepped up, then with gmin stepping.
    let options: Vec<&str> = seen
        .lines()
        .filter(|line| line.starts_with(".options"))
        .collect();
    assert_eq!(
        options,
        [
            ".options gminsteps=0 srcsteps=200 itl1=500",
            ".options gminsteps=200 itl1=500 itl2=500"
        ]
    );
    assert_eq!(seen.matches("run -n -b -r out.raw deck.cir in ").count(), 3);
    // It ran in a directory of its own, which was its home, and saw
    // nothing else of this process's environment.
    let run = seen.lines().next().unwrap();
    let (place, home) = run.split_once(" with home ").unwrap();
    let place = place.rsplit(" in ").next().unwrap();
    // (One of the two may be written through a link to the other.)
    assert_eq!(
        Path::new(place).file_name(),
        Path::new(home).file_name(),
        "{run}"
    );
    assert!(home.contains("/kept/run-"), "{run}");
    for line in seen
        .lines()
        .filter(|line| line.contains('=') && !line.starts_with('.'))
    {
        let name = line.split('=').next().unwrap();
        assert!(
            [
                "HOME",
                "PATH",
                "PWD",
                "OLDPWD",
                "SHLVL",
                "_",
                "__CF_USER_TEXT_ENCODING"
            ]
            .contains(&name),
            "the run saw {line}"
        );
    }
    // The help is part of what was run, not of what was asked: asked
    // again, the results are read.
    let again = runner
        .run(request(filter(), Analysis::op(), MINUTE))
        .await
        .unwrap();
    assert!(again.cached);
    assert_eq!(again.notes, outcome.notes);
}

#[cfg(unix)]
#[tokio::test]
async fn a_run_nothing_helps_fails_with_what_ngspice_said() {
    let directory = TempDir::new().unwrap();
    let (ngspice, seen) = stand_in(directory.path(), "nothing cures this");
    let (runner, _) = runner(Ok(ngspice), &directory.path().join("kept"));
    let error = runner
        .run(request(filter(), Analysis::op(), MINUTE))
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "ngspice found no operating point (DC solution failed -)"
    );
    // An operating point: as asked and two kinds of help. A transient
    // run has a third, a tighter step.
    let runs = |seen: &Path| fs::read_to_string(seen).unwrap().matches("run -n").count();
    assert_eq!(runs(&seen), 3);
    let tran = Analysis {
        tran: Some(Tran {
            step: 1e-5,
            stop: 1e-2,
            start: 0.0,
            max_step: None,
        }),
        ..Analysis::default()
    };
    runner
        .run(request(filter(), tran, MINUTE))
        .await
        .unwrap_err();
    assert_eq!(runs(&seen), 3 + 4);
}

#[tokio::test]
async fn without_ngspice_a_run_says_how_to_get_it() {
    let directory = TempDir::new().unwrap();
    let missing = Ngspice::at(directory.path().join("no-such-ngspice"));
    let (runner, events) = runner(missing, directory.path());
    let error = runner
        .run(request(filter(), Analysis::op(), MINUTE))
        .await
        .unwrap_err();
    assert!(matches!(error, SimError::Missing(_)));
    let said = error.to_string();
    assert!(
        said.starts_with("there is no ngspice (")
            && said.ends_with("`daudio doctor` says how to install it"),
        "{said}"
    );
    assert!(matches!(
        events.lock().unwrap().last().unwrap(),
        Event::RunFinished { ok: false, .. }
    ));
    assert_eq!(
        runner.wait(99).await.unwrap_err().to_string(),
        "there is no run 99"
    );
}
