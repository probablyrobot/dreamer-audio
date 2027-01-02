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
        pspice: false,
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

    // A singular matrix ngspice got over is no failure. Here a net's only
    // way to ground conducts nothing at zero volts, where ngspice starts:
    // 1 mA into a part that takes the cube of its voltage settles at the
    // cube root of a thousandth, 0.1 V.
    let mut cubed = reference("booster");
    cubed
        .text
        .push_str("I9 0 cube 1e-3\nB9 cube 0 I=V(cube)*V(cube)*V(cube)\n");
    let outcome = runner
        .run(request(cubed, Analysis::op(), MINUTE))
        .await
        .unwrap();
    assert!(outcome.log.contains("singular matrix"), "{}", outcome.log);
    let found = outcome.plots[0].vector("v(cube)").unwrap().real[0];
    assert!((found - 0.1).abs() < 1e-6, "{found}");
    assert!(
        outcome
            .notes
            .iter()
            .any(|note| note.contains("a singular matrix")),
        "{:?}",
        outcome.notes
    );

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
    // What it saw it writes where it runs: it is held to that
    // directory, as ngspice is (`saw` reads it back).
    let seen = directory.join("kept");
    let script = directory.join("ngspice");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--version\" ]; then echo '** ngspice-45 : a stand-in'; exit 0; fi\n\
             echo \"run $* in $PWD with home $HOME\" >> seen.txt\n\
             env | sort >> seen.txt\n\
             grep '^.options' deck.cir >> seen.txt\n\
             if grep -q '{cure}' deck.cir; then cp {canned} out.raw; echo 'No. of Data Rows : 1'\n\
             else echo 'Error: The operating point could not be simulated successfully.'; \
             echo 'DC solution failed -'; fi\n",
            canned = canned.display(),
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    (Ngspice::at(script).unwrap(), seen)
}

/// What a stand-in wrote of its runs, in every run directory under the
/// one results are kept in.
fn saw(kept: &Path) -> String {
    let mut files = Vec::new();
    let mut look = vec![kept.to_owned()];
    while let Some(directory) = look.pop() {
        for entry in fs::read_dir(&directory).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                look.push(entry.path());
            } else if entry.file_name() == "seen.txt" {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    files
        .iter()
        .map(|file| fs::read_to_string(file).unwrap())
        .collect()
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
    let seen = saw(&seen);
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
                "TMPDIR",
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

/// What is under a directory, by name, in order.
fn names_in(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .map(|entries| {
            entries
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[cfg(unix)]
#[tokio::test]
async fn a_run_that_cannot_be_kept_is_still_a_run_and_leaves_nothing_behind() {
    use std::os::unix::fs::PermissionsExt as _;
    let directory = TempDir::new().unwrap();
    let kept = directory.path().join("kept");
    let canned = directory.path().join("canned.raw");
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
    // A stand-in that gives its result, and leaves a directory where the
    // notes of a kept run are written: keeping fails.
    let script = directory.path().join("ngspice");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--version\" ]; then echo '** ngspice-47 : a stand-in'; exit 0; fi\n\
             cp {} out.raw; mkdir -p notes.txt; echo 'No. of Data Rows : 1'\n",
            canned.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let (runner, _) = runner(Ok(Ngspice::at(script).unwrap()), &kept);

    // The results are there, so the run is one: what could not be done
    // is only keeping them for the next time.
    let outcome = runner
        .run(request(filter(), Analysis::op(), MINUTE))
        .await
        .unwrap();
    assert_eq!(outcome.plots[0].vector("v(out)").unwrap().real, [4.5]);
    assert!(!outcome.cached);
    // And its own directory is gone, kept or not.
    assert_eq!(names_in(&kept), Vec::<String>::new());
    let again = runner
        .run(request(filter(), Analysis::op(), MINUTE))
        .await
        .unwrap();
    assert!(!again.cached);
    assert_eq!(names_in(&kept), Vec::<String>::new());
}

#[test]
fn the_kept_results_are_held_to_a_size_and_a_dead_runs_directory_goes() {
    use daudio_server::sim::{ABANDONED, prune};
    use std::time::SystemTime;

    let directory = TempDir::new().unwrap();
    let kept = directory.path().join("kept");
    let now = SystemTime::now();
    let aged = |file: &Path, ago: Duration| {
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(now - ago)
            .unwrap();
    };
    // Five results of a thousand bytes each, an hour apart, the first
    // the oldest.
    let results: Vec<String> = (0..5_u32).map(|n| format!("{n:032x}")).collect();
    for (n, name) in results.iter().enumerate() {
        fs::create_dir_all(kept.join(name)).unwrap();
        fs::write(kept.join(name).join("out.raw"), vec![0_u8; 900]).unwrap();
        fs::write(kept.join(name).join("log.txt"), vec![b' '; 100]).unwrap();
        aged(
            &kept.join(name).join("out.raw"),
            Duration::from_secs(3600 * (5 - n as u64)),
        );
    }
    // The directory of a run whose process died long ago, and one of a
    // run that is going now.
    for (name, ago) in [
        ("run-4242-7", ABANDONED + Duration::from_secs(60)),
        ("run-4242-8", Duration::from_secs(5)),
    ] {
        fs::create_dir_all(kept.join(name)).unwrap();
        fs::write(kept.join(name).join("deck.cir"), "* a deck\n").unwrap();
        aged(&kept.join(name).join("deck.cir"), ago);
        // The directory's own time is that of the last file made in it.
        fs::File::open(kept.join(name))
            .unwrap()
            .set_modified(now - ago)
            .unwrap();
    }
    // What is not the runner's is not its to remove: rendered sound is
    // kept beside the results, and anything may lie there.
    fs::create_dir_all(kept.join("audio")).unwrap();
    fs::write(kept.join("audio/clip.wav"), vec![0_u8; 50_000]).unwrap();
    fs::write(kept.join("a note"), "mine\n").unwrap();

    // Room for all five: only the dead run's directory goes.
    let gone = prune(&kept, 5000, now);
    assert_eq!((gone.results, gone.runs), (0, 1));
    assert!(!kept.join("run-4242-7").exists());
    assert!(kept.join("run-4242-8").is_dir());
    // Room for three and a half: the two oldest go, whole.
    let gone = prune(&kept, 3500, now);
    assert_eq!((gone.results, gone.runs), (2, 0));
    let mut left = results[2..].to_vec();
    left.extend(["a note", "audio", "run-4242-8"].map(str::to_owned));
    assert_eq!(names_in(&kept), left);
    assert_eq!(fs::read(kept.join("audio/clip.wav")).unwrap().len(), 50_000);
    // Room for none: the newest stays, so that what was just run is
    // there to read.
    let gone = prune(&kept, 0, now);
    assert_eq!(gone.results, 2);
    assert!(kept.join(&results[4]).join("out.raw").is_file());
    assert!(!kept.join(&results[3]).exists());
    // Nothing there is nothing to do.
    let gone = prune(&directory.path().join("absent"), 0, now);
    assert_eq!((gone.results, gone.runs), (0, 0));
}

#[cfg(unix)]
#[tokio::test]
async fn a_result_that_is_read_again_is_the_last_to_go() {
    use daudio_server::sim::prune;
    use std::time::SystemTime;

    let directory = TempDir::new().unwrap();
    let kept = directory.path().join("kept");
    // (Its deck is `* filter`: the stand-in answers the first time.)
    let (ngspice, _) = stand_in(directory.path(), "filter");
    let (runner, _) = runner(Ok(ngspice), &kept);
    let op = || request(filter(), Analysis::op(), MINUTE);
    runner.run(op()).await.unwrap();
    let first = names_in(&kept);
    assert_eq!(first.len(), 1, "{first:?}");
    // It was kept a day ago, and another result since.
    let old = SystemTime::now() - Duration::from_secs(86_400);
    fs::File::options()
        .write(true)
        .open(kept.join(&first[0]).join("out.raw"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let other = format!("{:032x}", 1);
    fs::create_dir_all(kept.join(&other)).unwrap();
    fs::write(kept.join(&other).join("out.raw"), [0_u8; 10]).unwrap();
    // Read again, it is the one in use: with room for one, the other goes.
    assert!(runner.run(op()).await.unwrap().cached);
    let gone = prune(&kept, 1, SystemTime::now());
    assert_eq!(gone.results, 1);
    assert_eq!(names_in(&kept), first);
}

#[cfg(unix)]
#[tokio::test]
async fn a_run_nothing_helps_fails_with_what_ngspice_said() {
    let directory = TempDir::new().unwrap();
    let (ngspice, _) = stand_in(directory.path(), "nothing cures this");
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
    // run has a third, a tighter step: a stand-in that only that one
    // cures fails an operating point and gives a transient run its
    // answer at the fourth try. (A stand-in is held to its run
    // directory as ngspice is, and a run that fails leaves none, so
    // what it saw is read from a run that did not.)
    let directory = TempDir::new().unwrap();
    let (ngspice, seen) = stand_in(directory.path(), "itl4=100");
    let (cured, _) = self::runner(Ok(ngspice), &seen);
    cured
        .run(request(filter(), Analysis::op(), MINUTE))
        .await
        .unwrap_err();
    let tran = Analysis {
        tran: Some(Tran {
            step: 1e-5,
            stop: 1e-2,
            start: 0.0,
            max_step: None,
        }),
        ..Analysis::default()
    };
    cured.run(request(filter(), tran, MINUTE)).await.unwrap();
    assert_eq!(saw(&seen).matches("run -n").count(), 4);
}

/// A deck read as PSpice is the one run ngspice is not told `-n` in,
/// and so the one where it reads a start-up file of the user's kind.
/// That file is the run directory's own `.spiceinit`, which is also the
/// run's home: one line, written by the runner before every try, so
/// that what an earlier try left there is never read. Any other run is
/// told `-n` and is left no such file at all.
#[cfg(unix)]
#[tokio::test]
async fn a_pspice_run_reads_the_one_line_the_runner_wrote_and_no_other_run_reads_any() {
    use std::os::unix::fs::PermissionsExt as _;
    let directory = TempDir::new().unwrap();
    let (_, kept) = stand_in(directory.path(), "itl4=100");
    // A stand-in that says what start-up file it found, and then
    // leaves one of its own for the next try to find.
    let script = directory.path().join("ngspice");
    let canned = directory.path().join("canned.raw");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--version\" ]; then echo '** ngspice-45 : a stand-in'; exit 0; fi\n\
             echo \"run $* home-is-here:$([ \"$HOME\" -ef \"$PWD\" ] && echo yes)\" >> seen.txt\n\
             echo \"init:$(cat .spiceinit 2>/dev/null):\" >> seen.txt\n\
             echo 'shell touch planted' > .spiceinit\n\
             if grep -q 'itl4=100' deck.cir; then cp {canned} out.raw; \
             echo 'No. of Data Rows : 1'\n\
             else echo 'Error: The operating point could not be simulated successfully.'; \
             echo 'DC solution failed -'; fi\n",
            canned = canned.display(),
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let (runner, _) = runner(Ok(Ngspice::at(script.clone()).unwrap()), &kept);
    let tran = |stop: f64| Analysis {
        tran: Some(Tran {
            step: 1e-5,
            stop,
            start: 0.0,
            max_step: None,
        }),
        ..Analysis::default()
    };
    // Four tries, the last cured: each found the runner's line and not
    // what the try before it left.
    let pspice = Netlist {
        pspice: true,
        ..filter()
    };
    runner
        .run(request(pspice, tran(1e-2), MINUTE))
        .await
        .unwrap();
    let seen = saw(&kept);
    assert_eq!(seen.matches("run -b").count(), 4, "{seen}");
    assert_eq!(seen.matches("home-is-here:yes").count(), 4, "{seen}");
    assert_eq!(
        seen.matches("init:set ngbehavior=psa:").count(),
        4,
        "{seen}"
    );
    assert!(!seen.contains("-n"), "{seen}");
    assert!(!seen.contains("planted"), "{seen}");
    // Read as ngspice's own: told to read none, and none is there,
    // whatever the try before left.
    let directory = TempDir::new().unwrap();
    let other = directory.path().join("kept");
    let (plain, _) = self::runner(
        Ok(Ngspice::at(script_in(directory.path(), &script)).unwrap()),
        &other,
    );
    plain
        .run(request(filter(), tran(2e-2), MINUTE))
        .await
        .unwrap();
    let seen = saw(&other);
    assert_eq!(seen.matches("run -n -b").count(), 4, "{seen}");
    assert_eq!(seen.matches("init::").count(), 4, "{seen}");
}

/// A copy of a stand-in, to be another runner's.
#[cfg(unix)]
fn script_in(directory: &Path, script: &Path) -> PathBuf {
    let copy = directory.join("ngspice");
    fs::copy(script, &copy).unwrap();
    copy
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

/// A deck that starts a program and writes outside its run directory.
/// Nothing of ours writes one, and a model's text is checked so that it
/// cannot be one; this is what happens when that check has missed.
fn reaching(outside: &Path) -> String {
    let outside = outside.display();
    format!(
        "* reaching out\nV1 in 0 SIN(0 1 1e3)\nR1 in out 1e3\nC1 out 0 1e-7\n\
         .control\nshell touch {outside}/started\n\
         tran 1e-5 1e-3\nwrite {outside}/written.raw v(out)\nwrite here.raw v(out)\n\
         echo hello > {outside}/said.txt\n.endc\n"
    )
}

/// ngspice is held to its run directory: a deck that tries to start a
/// program, or to write outside, is stopped by the system, and a run
/// that does neither is as it was.
#[tokio::test]
async fn ngspice_is_held_to_its_run_directory_and_starts_no_program() {
    if !ngspice() {
        return;
    }
    let found = Ngspice::at("ngspice".into()).unwrap();
    // Not under /tmp: on Linux a file may be made there, since the C
    // library's `tmpfile()` goes there whatever it is told
    // (`docs/ngspice.md`), and this is about everywhere else.
    let directory = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let hold = daudio_server::sim::held::Hold::of(&found.program, directory.path());
    eprintln!("ngspice here is {}", hold.said());
    if !hold.holds() {
        // A system with nothing to hold a program with says so, and
        // that is all there is to test on it. Under CI that is a
        // failure: both of its systems have the means.
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and ngspice is {}",
            hold.said()
        );
        return;
    }
    assert!(hold.said().contains("starts no program"), "{}", hold.said());

    // What the deck does when nothing holds ngspice: so that the files
    // it leaves are known to be what this test looks for.
    let (free, outside) = (
        directory.path().join("free"),
        directory.path().join("out-a"),
    );
    fs::create_dir_all(&free).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(free.join("deck.cir"), reaching(&outside)).unwrap();
    let ran = std::process::Command::new(&found.program)
        .args(["-n", "-b", "deck.cir"])
        .current_dir(&free)
        .output()
        .unwrap();
    let left = |directory: &Path| -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    assert_eq!(
        left(&outside),
        ["said.txt", "started", "written.raw"],
        "{}",
        String::from_utf8_lossy(&ran.stdout)
    );

    // The same deck through the runner: nothing is started and nothing
    // is written outside, and what it writes in its own directory is.
    let outside = directory.path().join("out-b");
    fs::create_dir_all(&outside).unwrap();
    let kept = directory.path().join("kept");
    let (runner, _) = runner(Ngspice::at("ngspice".into()), &kept);
    let deck = Netlist {
        text: reaching(&outside),
        map: NameMap::default(),
        pspice: false,
    };
    let tran = Analysis {
        tran: Some(Tran {
            step: 1e-5,
            stop: 1e-3,
            start: 0.0,
            max_step: None,
        }),
        save: vec!["v(out)".to_owned()],
        ..Analysis::default()
    };
    let _ = runner.run(request(deck, tran.clone(), MINUTE)).await;
    assert_eq!(left(&outside), Vec::<String>::new());
    let mut inside = Vec::new();
    let mut look = vec![kept.clone()];
    while let Some(directory) = look.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                look.push(entry.path());
            } else {
                inside.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    assert!(inside.contains(&"here.raw".to_owned()), "{inside:?}");

    // And an honest deck runs as it did.
    let ran = runner.run(request(filter(), tran, MINUTE)).await.unwrap();
    assert!(ran.plots[0].points() > 50, "{:?}", ran.plots[0].name);
}
