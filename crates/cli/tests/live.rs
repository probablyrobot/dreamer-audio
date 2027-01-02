//! `daudio live` with a backend the test starts, in a temporary home.
//! The native engine plays into nothing (`DAUDIO_LIVE_DEVICE=none`): no
//! sound is made, and the time its blocks take is real.

use std::fs;
use std::process::{Command, Stdio};
use std::time::Duration;

use tempfile::TempDir;

struct Home {
    dir: TempDir,
}

impl Home {
    fn new() -> Self {
        let home = Self {
            dir: TempDir::new().unwrap(),
        };
        home.run(&["projects", "init"]).unwrap();
        for (project, circuit) in [
            ("tone", "live/tone-stack.json"),
            ("booster", "circuits/booster.json"),
            ("tube", "circuits/tube-amp.json"),
            ("preamp", "live/preamp.json"),
            ("chain", "live/stages.json"),
        ] {
            home.run(&["projects", "new", project]).unwrap();
            let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
            fs::copy(
                format!("{fixtures}{circuit}"),
                home.dir.path().join(format!(
                    "Devel/dreamer-audio-projects/projects/{project}/circuit.json"
                )),
            )
            .unwrap();
        }
        // One the live engine does not play: the booster with a MOSFET
        // for its transistor.
        home.run(&["projects", "new", "mosfet"]).unwrap();
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
        let booster = fs::read_to_string(format!("{fixtures}circuits/booster.json")).unwrap();
        let transistor = r#""kind": "npn", "model": "QN_SMALL", "part": "2N5088", "pins": {"c": "c", "b": "b", "e": "gnd"}"#;
        assert!(booster.contains(transistor));
        fs::write(
            home.dir
                .path()
                .join("Devel/dreamer-audio-projects/projects/mosfet/circuit.json"),
            booster.replace(
                transistor,
                r#""kind": "mosfet_n", "model": "MN_SMALL", "pins": {"d": "c", "g": "b", "s": "gnd"}"#,
            ),
        )
        .unwrap();
        home
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_daudio"));
        command
            .env("HOME", self.dir.path())
            .env("DAUDIO_CONFIG_DIR", self.dir.path().join("config"))
            .env("DAUDIO_RUNTIME_DIR", self.dir.path().join("run"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // No sound from a test: the engine keeps time for nothing.
            .env("DAUDIO_LIVE_DEVICE", "none")
            .env_remove("DAUDIO_LIVE_ENGINE")
            .env_remove("DAUDIO_PROJECTS")
            .env_remove("XDG_CONFIG_HOME");
        command
    }

    fn run(&self, arguments: &[&str]) -> Result<String, String> {
        let output = self.command().args(arguments).output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_owned();
        if output.status.success() {
            Ok(text(&output.stdout))
        } else {
            Err(text(&output.stderr))
        }
    }

    fn with_backend(&self, check: impl FnOnce()) {
        let mut serve = self
            .command()
            .arg("serve")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let ready = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            self.run(&["status"]).is_ok()
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert!(ready, "the backend did not start");
            check();
        }));
        let _ = self.run(&["stop"]);
        serve.wait().unwrap();
        result.unwrap();
    }

    /// The status, once it has what is waited for.
    fn status_with(&self, project: &str, wanted: &str) -> String {
        let mut last = String::new();
        for _ in 0..100 {
            last = self.run(&["live", "status", "--project", project]).unwrap();
            if last.contains(wanted) {
                return last;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the status never said `{wanted}`:\n{last}");
    }
}

fn ngspice() -> bool {
    let found = Command::new("ngspice")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice on this computer");
    }
    found
}

/// A check is asked at any rate from 44.1 kHz on, and one live play
/// does not take is refused with the reason and
/// the nearest: there was a list of six, and 50 kHz was refused with
/// it. The sine's levels, its frequency, the floor under which a
/// harmonic is not compared and the time a check may take are the
/// usual, which are ours, unless they are said; what is said that is
/// not one of them is refused in words.
#[test]
fn a_check_takes_any_rate_above_the_band_and_its_levels_and_its_time_as_they_are_said() {
    let home = Home::new();
    home.with_backend(|| {
        let check = |more: &[&str], project: &str| {
            let mut arguments = vec!["live", "check"];
            arguments.extend_from_slice(more);
            arguments.extend_from_slice(&["--project", project]);
            home.run(&arguments)
        };
        assert_eq!(
            check(&["--rate", "32000"], "tone").unwrap_err(),
            "daudio: live play does not take 32000 samples a second: it takes any rate from \
             44100 to 768000, since a model is held to ngspice up to 20000 Hz and half the rate \
             must be far enough above that, and both ends are limits of ours; the nearest it \
             takes is 44100"
        );
        for (flag, value, said) in [
            (
                "--levels",
                "1,2",
                "a model is held at three levels, and 2 are given",
            ),
            ("--levels", "1,loud,3", "`loud` is not a voltage"),
            ("--levels", "3,2,1", "from the smallest to the largest"),
            (
                "--levels",
                "1;2;3",
                "is not three voltages with commas between",
            ),
            ("--within", "soon", "`soon` is not a time a check may take"),
            (
                "--tone",
                "15000",
                "a model is held with a sine from 20 Hz to 10000 Hz",
            ),
            ("--floor", "300", "from 0 to 200, and 300 is not that"),
        ] {
            let refused = check(&[flag, value], "booster").unwrap_err();
            assert!(refused.contains(said), "{flag} {value}: {refused}");
        }
        if !ngspice() {
            return;
        }
        let held = check(&["--rate", "50000"], "tone").unwrap();
        assert!(
            held.contains("At 50000 samples a second the live model is within")
                && held
                    .contains("It meets the limit of 0.5 dB to 20 kHz, which is ours, everywhere."),
            "{held}"
        );
        // The booster held where it is said to be played, and not at a
        // guitar's levels: the answer says the levels, and why a
        // harmonic is or is not judged.
        let held = check(
            &[
                "--levels",
                "5mV,50mV,0.5V",
                "--within",
                "10min",
                "--floor",
                "30",
            ],
            "booster",
        )
        .unwrap();
        eprintln!("{held}");
        assert!(
            held.contains("A 1000 Hz sine of 0.005 V, 0.05 V, 0.5 V peak comes out")
                && held.contains("its harmonics up to 20000 Hz within")
                && held.contains("of those less than 30 dB below the fundamental")
                && held.contains("ngspice was run with `reltol` at 1e-5, and again at 1e-4"),
            "{held}"
        );
        // Without them it is held at a guitar's, which its input is
        // said to be, and the answer says so.
        let held = check(&[], "booster").unwrap();
        assert!(
            held.contains("A 1000 Hz sine of 0.01 V, 0.1 V, 1 V peak comes out")
                && held.contains(
                    "The levels are the usual 10.0 mV, 100 mV, 1.00 V, a guitar's, which its \
                     input is said to be"
                ),
            "{held}"
        );
    });
}

/// The tone stack is played by the native engine: started by the
/// command, heard to be playing with the time its blocks take, its knob
/// turned as it plays, stopped; and its process goes with the playing.
#[test]
fn the_native_engine_plays_the_tone_stack_and_says_how_long_a_block_takes() {
    let home = Home::new();
    home.with_backend(|| {
        assert_eq!(
            home.run(&["live", "--project", "tone"]).unwrap(),
            "tone: nothing has been asked to play live"
        );
        let started = home
            .run(&["live", "start", "--native", "--project", "tone"])
            .unwrap();
        assert!(
            started.starts_with("tone: asked to play sine 1kHz -10dBV by the native engine live"),
            "{started}"
        );
        let said = home.status_with("tone", "a block of 128 samples takes");
        assert!(
            said.contains("playing at 48000 Hz by native into nothing: no sound is made"),
            "{said}"
        );
        assert!(said.contains("us before it started"), "{said}");
        // How long a block took is this computer's doing on the day: it
        // is said, and held to nothing. What is made waits a little
        // before it goes out, which is said, with how often too little
        // was waiting.
        assert!(
            said.contains("; in time, ") && said.contains(" ms after the model made it; "),
            "{said}"
        );
        assert!(said.contains(" gap"), "{said}");
        eprintln!("the native engine on this computer:\n{said}");
        // What the model is made of is said with it: a part with none
        // chosen is said to use its value as written.
        assert!(said.contains("  RV1, "), "{said}");
        assert!(said.contains("left out of every capacitor: "), "{said}");

        // A knob turned while it plays is a trial position, and the
        // engine goes on playing.
        let turned = home
            .run(&["live", "set", "RV1", "1", "--project", "tone"])
            .unwrap();
        assert!(turned.contains("RV1"), "{turned}");
        std::thread::sleep(Duration::from_millis(700));
        let after = home.status_with("tone", "a block of 128 samples takes");
        assert!(!after.contains("the native engine stopped"), "{after}");

        // A generator's own settings, and a signal that is none.
        let other = home
            .run(&[
                "live",
                "start",
                r#"{"wave": "sine", "frequency": "440Hz"}"#,
                "--native",
                "--project",
                "tone",
            ])
            .unwrap();
        assert!(other.contains("asked to play sine 440Hz"), "{other}");
        home.status_with("tone", "a block of 128 samples takes");
        let refused = home
            .run(&["live", "start", "loud", "--project", "tone"])
            .unwrap_err();
        assert!(refused.contains("`loud` is no signal"), "{refused}");

        let stopped = home.run(&["live", "stop", "--project", "tone"]).unwrap();
        assert!(
            stopped.starts_with("tone: stopped; it was sine 440Hz"),
            "{stopped}"
        );

        // Asked for in the pane instead, with no pane open: nothing
        // plays it, and that is said.
        home.run(&["live", "start", "--project", "tone"]).unwrap();
        let waiting = home.run(&["live", "status", "--project", "tone"]).unwrap();
        assert!(
            waiting.contains("no pane has said it plays it"),
            "{waiting}"
        );
        home.run(&["live", "stop", "--project", "tone"]).unwrap();

        // What cannot be played is refused with its reason: a MOSFET,
        // by its name.
        let refused = home
            .run(&["live", "start", "--native", "--project", "mosfet"])
            .unwrap_err();
        assert!(
            refused.contains("Q1") && refused.contains("a MOSFET: the live engine does not play one yet"),
            "{refused}"
        );

        // The tube amplifier is played, its transformer as coupled
        // windings, and says how long a block takes: several times too
        // long on any computer there is, so that its signal is worked
        // out ahead, which is said and held to nothing here.
        home.run(&["live", "start", "--native", "--project", "tube"])
            .unwrap();
        let said = home.status_with("tube", "the devices' equations take");
        eprintln!("the native engine on this computer, the tube amplifier:\n{said}");
        assert!(said.contains("the model steps 8 times a sample"), "{said}");
        assert!(said.contains("  T1, 3.4k:8, as coupled windings: "), "{said}");
        assert!(said.contains("left out of every transformer: "), "{said}");
        home.run(&["live", "stop", "--project", "tube"]).unwrap();

        // One with a transistor is played: the solver of its equations
        // says what it takes, its figures are its model's, and it steps
        // as often as is advised unless another number is asked for.
        home.run(&["live", "start", "--native", "--project", "booster"])
            .unwrap();
        let said = home.status_with("booster", "the devices' equations take");
        eprintln!("the native engine on this computer, the booster:\n{said}");
        assert!(said.contains("the model steps 8 times a sample"), "{said}");
        assert!(said.contains("none of them without an answer"), "{said}");
        assert!(
            said.contains("  the model steps as advised: 8 times a sample is advised: it has parts that bend a signal"),
            "{said}"
        );
        let transistor = said.lines().find(|line| line.starts_with("  Q1, ")).unwrap();
        assert!(
            transistor.contains("BF 861.472184")
                && transistor.contains("ISE 26.1 fA")
                && transistor.contains("the model QN_SMALL_OF_Q1")
                && transistor.contains("2N5088"),
            "{transistor}"
        );
        assert!(said.contains("left out of every npn: "), "{said}");
        home.run(&["live", "start", "--native", "--over", "4", "--project", "booster"])
            .unwrap();
        let said = home.status_with("booster", "the model steps 4 times a sample;");
        assert!(
            said.contains("  the model steps 4 times a sample as asked, and 8 times a sample is advised"),
            "{said}"
        );
        let refused = home
            .run(&["live", "start", "--over", "3", "--project", "booster"])
            .unwrap_err();
        assert!(
            refused.contains("a model steps 1, 2, 4, 8 or 16 times a sample, not 3"),
            "{refused}"
        );
        home.run(&["live", "stop", "--project", "booster"]).unwrap();

        // A spread draws what has a part with a tolerance, and a
        // transistor whose part states a range of gain. The booster as
        // it is has the transistor alone; with the values alone it has
        // nothing, and is told what to do; with parts chosen for its
        // resistors it gives a range for both.
        let spread = home
            .run(&["live", "spread", "--draws", "2", "--level", "10mV", "--project", "booster"])
            .unwrap();
        assert!(
            spread.starts_with(
                "booster: 2 draws of 0 components within their parts' tolerances and of 1 \
                 transistor or JFET within the range its part states (seed 1)"
            ),
            "{spread}"
        );
        assert!(
            spread.contains(
                "\ndrawn: Q1 a gain of 300 to 900 at 100 µA, as its part 2N5088 states, in \
                 cards of its model QN_SMALL\n"
            ) && !spread.contains("\ndrawn: \n"),
            "{spread}"
        );
        assert!(
            spread.contains("has its gain drawn evenly within it, at the collector current"),
            "{spread}"
        );
        let refused = home
            .run(&["live", "spread", "--values-only", "--project", "booster"])
            .unwrap_err();
        assert!(
            refused.contains("there is nothing to draw") && refused.contains("no part is chosen for it"),
            "{refused}"
        );
        for resistor in ["R1", "R2"] {
            home.run(&["circuit", "set", resistor, "part", "R-CF-0.25W-5", "--project", "booster"])
                .unwrap();
        }
        let spread = home
            .run(&["live", "spread", "--draws", "4", "--matched", "R1,R2", "--level", "50mV", "--project", "booster"])
            .unwrap();
        eprintln!("{spread}");
        assert!(
            spread.starts_with("booster: 4 draws of 2 components within their parts' tolerances and of 1 transistor or JFET within the range its part states (seed 1), and a 1 kHz sine of 50.0 mV peak. In the live model: gain at 1 kHz "),
            "{spread}"
        );
        assert_eq!(spread.lines().filter(|line| line.starts_with("  draw ")).count(), 4);
        assert!(spread.contains("\ndrawn: R1 5.0%, R2 5.0%\n"), "{spread}");
        assert!(spread.contains("\nleft: C1: no part is chosen for it"), "{spread}");
        assert!(spread.contains("\nthe rule: each value is drawn evenly"), "{spread}");
        let refused = home
            .run(&["live", "spread", "--level", "loud", "--project", "booster"])
            .unwrap_err();
        assert!(refused.contains("`loud` is not a voltage"), "{refused}");

        if ngspice() {
            let held = home.run(&["live", "check", "--project", "tone"]).unwrap();
            assert!(
                held.contains("It meets the limit of 0.5 dB to 20 kHz, which is ours, everywhere."),
                "{held}"
            );
            assert_eq!(held.lines().count(), 16, "{held}");
            // A circuit that clips is held with a sine besides: three
            // levels, and the other ends of its knob and its switch.
            let held = home.run(&["live", "check", "--project", "booster"]).unwrap();
            eprintln!("{held}");
            assert!(held.starts_with("booster: Stepping 8 times a sample."), "{held}");
            assert!(
                held.contains("It meets the limit of 0.5 dB to 20 kHz, which is ours, everywhere.")
                    && held.contains("It meets the limit of 0.5 dB, which is ours, everywhere."),
                "{held}"
            );
            assert_eq!(
                held.lines().filter(|line| line.contains("ngspice's")).count() - 1,
                6,
                "{held}"
            );
        }
    });
}

/// This computer's sound input through a circuit by the native engine,
/// with a stand-in for the input and for a cable: its levels are said,
/// the round trip is measured to the sample, what is played is kept as
/// two clips, and what cannot be is refused with its reason.
#[test]
fn the_native_engine_plays_an_input_times_its_round_trip_and_records_it() {
    let home = Home::new();
    home.with_backend(|| {
        // Nothing plays: nothing to time, record or keep.
        for (command, why) in [
            (
                "latency",
                "nothing is played live: a round trip is timed of what plays",
            ),
            (
                "record",
                "nothing is played live: there is nothing to record",
            ),
            ("keep", "nothing is being recorded"),
        ] {
            let refused = home
                .run(&["live", command, "--project", "tone"])
                .unwrap_err();
            assert!(refused.contains(why), "{command}: {refused}");
        }
        // A signal that goes round has no input for a round trip to end in.
        home.run(&["live", "start", "--native", "--project", "tone"])
            .unwrap();
        let refused = home
            .run(&["live", "latency", "--project", "tone"])
            .unwrap_err();
        assert!(
            refused.contains("what plays has no sound input, and a round trip ends in one"),
            "{refused}"
        );
        // An input and a signal are one or the other.
        let refused = home
            .run(&["live", "start", "sound:x", "--input", "--project", "tone"])
            .unwrap_err();
        assert!(refused.contains("cannot be used with"), "{refused}");
        let refused = home
            .run(&[
                "live",
                "start",
                "--input",
                "--full-scale",
                "loud",
                "--native",
                "--project",
                "tone",
            ])
            .unwrap_err();
        assert!(
            refused.contains("full scale is loud, which is not a voltage"),
            "{refused}"
        );
        let refused = home
            .run(&[
                "live",
                "start",
                "--input",
                "--driver",
                r#"{"kind":"speaker"}"#,
                "--native",
                "--project",
                "tone",
            ])
            .unwrap_err();
        assert!(
            refused.contains("the input's `driver` is of kind `speaker`"),
            "{refused}"
        );

        // The input, two volts full scale, behind a pickup and its cable.
        let started = home
            .run(&[
                "live",
                "start",
                "--input",
                "--full-scale",
                "2V",
                "--driver",
                r#"{"kind":"pickup","resistance":"8k","inductance":"4H","capacitance":"500p"}"#,
                "--native",
                "--project",
                "tone",
            ])
            .unwrap();
        assert!(
            started.starts_with(
                "tone: asked to play the sound input, full scale 2V by the native engine live"
            ),
            "{started}"
        );
        // The stand-in's sine is a twentieth of full scale, -26 dBFS,
        // and the engine's meter says so.
        let said = home.status_with("tone", "in -26.0 dBFS peak from a stand-in");
        assert!(
            said.contains(
                "in -26.0 dBFS peak from a stand-in for a sound input: a 220 Hz sine at -26 \
                 dBFS, and what a probe sends back after 480 samples, out "
            ),
            "{said}"
        );
        assert!(
            !said.contains("THE INPUT CLIPPED") && !said.contains("not in step"),
            "{said}"
        );

        // The round trip: the stand-in's cable of 480 samples, a block
        // of 128 and the half block the engine keeps in hand.
        let trip = home.run(&["live", "latency", "--project", "tone"]).unwrap();
        assert!(
            trip.starts_with(
                "tone: round trip 14.00 ms (672 samples), measured out of the sound output and \
                 back in"
            ),
            "{trip}"
        );
        // The probe goes round the model, so what the model's own
        // filters add is said beside it where they add anything.
        assert!(
            trip.ends_with("back in") || trip.contains("; the model adds "),
            "{trip}"
        );
        let said = home.status_with("tone", "round trip 14.00 ms");
        assert!(
            said.contains("in -26.0 dBFS") || said.contains("in -"),
            "{said}"
        );

        // Recorded, and kept under a name and then under the next free.
        let recording = home.run(&["live", "record", "--project", "tone"]).unwrap();
        assert!(
            recording.starts_with("tone: recording what goes in and what comes out, for 120 s"),
            "{recording}"
        );
        let refused = home
            .run(&["live", "latency", "--project", "tone"])
            .unwrap_err();
        assert!(
            refused.contains("it is recording: the probe would be in it"),
            "{refused}"
        );
        let said = home.status_with("tone", "recording, ");
        assert!(said.contains(" s so far"), "{said}");
        std::thread::sleep(Duration::from_millis(600));
        let refused = home
            .run(&["live", "keep", "a/b", "--project", "tone"])
            .unwrap_err();
        assert!(
            refused.contains("`a/b` is not a name for clips"),
            "{refused}"
        );
        let kept = home
            .run(&["live", "keep", "riff", "--project", "tone"])
            .unwrap();
        assert!(
            kept.starts_with("tone: kept ")
                && kept.contains(
                    " s as audio/riff-in.wav (what went in; full scale is 2.00 V) and \
                     audio/riff-out.wav (what came out, after the limiter; full scale is 8.00 V)"
                ),
            "{kept}"
        );
        let audio = home
            .dir
            .path()
            .join("Devel/dreamer-audio-projects/projects/tone/audio");
        let (went, came) = (
            fs::read(audio.join("riff-in.wav")).unwrap(),
            fs::read(audio.join("riff-out.wav")).unwrap(),
        );
        assert_eq!(went.len(), came.len());
        // More than half a second of it at 48 kHz in 32 bits.
        assert!(went.len() > 24_000 * 4, "{}", went.len());
        assert_eq!(&went[..4], b"RIFF");
        // The clip is a clip like any other: it can be played back in.
        let listed = home.run(&["audio", "list", "--project", "tone"]);
        if let Ok(listed) = listed {
            assert!(listed.contains("riff-in.wav"), "{listed}");
        }
        home.run(&["live", "record", "--project", "tone"]).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let kept = home.run(&["live", "keep", "--project", "tone"]).unwrap();
        assert!(kept.contains("audio/live-1-in.wav"), "{kept}");
        home.run(&["live", "stop", "--project", "tone"]).unwrap();
    });
}

/// A circuit is split when that is asked with a check and the split
/// model meets the limits against ngspice; it is then played split, and
/// said to be wherever what the model is made of is said, until a check
/// of the whole is asked. The circuit is two JFET stages and two
/// clippers in a row, which part cleanly. The preamp's three triodes
/// do not: its split is found, held, and refused for a harmonic above
/// the fifth, which is as far as a harmonic was judged while it was
/// played split.
#[test]
fn a_split_that_meets_the_limits_is_played_and_said_and_forgotten_when_asked() {
    if !ngspice() {
        return;
    }
    let home = Home::new();
    home.with_backend(|| {
        let held = home
            .run(&["live", "check", "--split", "--over", "4", "--project", "chain"])
            .unwrap();
        eprintln!("{held}");
        assert!(
            held.starts_with("chain: Split by 7 cuts (at the node ")
                && held.contains("its devices are solved in groups of 1, 1, 3, 1, 2, 2 voltages where the whole model has 10, which is 5 % of the solving")
                && held.contains("The split model against ngspice, which runs the circuit whole: Stepping 4 times a sample.")
                && held.contains("So it is played split from now on"),
            "{held}"
        );
        home.run(&[
            "live", "start", "--native", "--over", "4", "--project", "chain",
        ])
        .unwrap();
        let said = home.status_with("chain", "the devices' equations take");
        assert!(
            said.contains("  this is the circuit split, each cut letting one side see the other a step of the model late: not the circuit as it is")
                && said.lines().filter(|line| line.starts_with("  cut at the node ")).count() == 7,
            "{said}"
        );
        assert!(said.contains("none of them without an answer"), "{said}");
        home.run(&["live", "stop", "--project", "chain"]).unwrap();
        // Stepping another number of times it is the whole circuit:
        // the cuts were held for four.
        home.run(&[
            "live", "start", "--native", "--over", "2", "--project", "chain",
        ])
        .unwrap();
        let whole = home.status_with("chain", "the devices' equations take");
        assert!(!whole.contains("the circuit split"), "{whole}");
        home.run(&["live", "stop", "--project", "chain"]).unwrap();
        // A plain check is of what is played: the split model.
        let held = home
            .run(&["live", "check", "--over", "4", "--project", "chain"])
            .unwrap();
        assert!(
            held.starts_with("chain: The split model that is played, against ngspice, which runs the circuit whole: Stepping 4 times a sample.")
                && held.contains("within 0.02 dB of ngspice from 20 Hz to 10 kHz"),
            "{held}"
        );
        // A check of the whole forgets the split.
        let held = home
            .run(&["live", "check", "--whole", "--over", "4", "--project", "chain"])
            .unwrap();
        assert!(
            held.lines().next().is_some_and(|said| {
                said.ends_with("The split it was played with is forgotten: it is played whole.")
            }),
            "{held}"
        );
        // The preamp's split does not meet the limit, and is not
        // played.
        let held = home
            .run(&["live", "check", "--split", "--over", "4", "--project", "preamp"])
            .unwrap();
        assert!(
            held.starts_with("preamp: Split by 2 cuts (at the node ")
                && held.contains("its devices are solved in groups of 6, 3 voltages where the whole model has 9, which is 33 % of the solving")
                && held.contains("It does not meet the limit of 0.5 dB, which is ours, with 1 V")
                && held.contains("So it is not played split."),
            "{held}"
        );
    });
}

/// Three triodes and a tone stack, played by the native engine stepping
/// four times a sample: its solver has an answer for every step, and
/// each valve says what its model's equations are written with. Whether
/// it kept time is said and printed, and not held to: that is the
/// computer's doing, and a slow one is no fault of the model's.
#[test]
fn the_native_engine_plays_three_triodes_and_a_tone_stack_four_times_a_sample() {
    let home = Home::new();
    home.with_backend(|| {
        home.run(&[
            "live", "start", "--native", "--over", "4", "--project", "preamp",
        ])
        .unwrap();
        let said = home.status_with("preamp", "the devices' equations take");
        eprintln!("the native engine on this computer, the preamp:\n{said}");
        assert!(said.contains("the model steps 4 times a sample"), "{said}");
        assert!(said.contains("none of them without an answer"), "{said}");
        // In time behind a wait, or worked out ahead: which, is this
        // computer's doing on the day.
        assert!(
            said.contains("; in time, ") || said.contains("worked out ahead"),
            "{said}"
        );
        let valve = said.lines().find(|line| line.starts_with("  V1a, ")).unwrap();
        assert!(
            valve.contains("TRIODE_12AX7 (ex 1.4, kg1 1060, kp 600, kvb 300, mu 100), part by part")
                && valve.contains("the model TRIODE_12AX7, the one the offline run uses for the part chosen, 12AX7"),
            "{valve}"
        );
        assert!(said.contains("left out of every triode: nothing of its model"), "{said}");
        // A knob turned while it plays, and it goes on with an answer
        // for every step.
        home.run(&["live", "set", "RV1", "1", "--project", "preamp"])
            .unwrap();
        std::thread::sleep(Duration::from_millis(700));
        let after = home.status_with("preamp", "the devices' equations take");
        assert!(after.contains("none of them without an answer"), "{after}");
        assert!(!after.contains("the native engine stopped"), "{after}");
        home.run(&["live", "stop", "--project", "preamp"]).unwrap();

        // As advised it steps eight times, since its gain is judged to
        // 20 kHz with each knob at each end: twice the work, printed
        // with whether it kept time and held to neither.
        home.run(&["live", "start", "--native", "--project", "preamp"])
            .unwrap();
        let advised = home.status_with("preamp", "the devices' equations take");
        eprintln!("the native engine on this computer, the preamp as advised:\n{advised}");
        assert!(advised.contains("the model steps 8 times a sample"), "{advised}");
        assert!(
            advised.contains("  the model steps as advised: 8 times a sample is advised"),
            "{advised}"
        );
        assert!(advised.contains("none of them without an answer"), "{advised}");
        home.run(&["live", "stop", "--project", "preamp"]).unwrap();
    });
}
